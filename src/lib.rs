//! Logique Git de ferrogit (sans interface).
use git2::{
    build::CheckoutBuilder, BranchType, DiffFormat, DiffOptions, Repository, Sort, Status,
    StatusOptions,
};
use std::path::Path;

pub type Resultat<T> = Result<T, git2::Error>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Etat {
    Nouveau,
    Modifie,
    Supprime,
    Renomme,
    Conflit,
}

/// Un fichier avec son etat dans l'index (pret a commiter) et dans le dossier de travail.
#[derive(Debug, Clone, PartialEq)]
pub struct Fichier {
    pub chemin: String,
    pub index: Option<Etat>,
    pub arbre: Option<Etat>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Branche {
    pub nom: String,
    pub courante: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    pub id: String,
    pub auteur: String,
    pub titre: String,
    pub date: i64,
}

pub struct Depot {
    repo: Repository,
}

impl Depot {
    pub fn ouvrir(chemin: impl AsRef<Path>) -> Resultat<Self> {
        Ok(Self { repo: Repository::open(chemin)? })
    }

    pub fn branche_courante(&self) -> Option<String> {
        self.repo.head().ok()?.shorthand().map(String::from)
    }

    pub fn statut(&self) -> Resultat<Vec<Fichier>> {
        let mut opts = StatusOptions::new();
        opts.include_untracked(true).recurse_untracked_dirs(true);
        let mut out = Vec::new();
        for e in self.repo.statuses(Some(&mut opts))?.iter() {
            let s = e.status();
            let conflit = s.contains(Status::CONFLICTED);
            let index = if conflit {
                Some(Etat::Conflit)
            } else if s.contains(Status::INDEX_NEW) {
                Some(Etat::Nouveau)
            } else if s.contains(Status::INDEX_MODIFIED) {
                Some(Etat::Modifie)
            } else if s.contains(Status::INDEX_DELETED) {
                Some(Etat::Supprime)
            } else if s.contains(Status::INDEX_RENAMED) {
                Some(Etat::Renomme)
            } else {
                None
            };
            let arbre = if conflit {
                None
            } else if s.contains(Status::WT_NEW) {
                Some(Etat::Nouveau)
            } else if s.contains(Status::WT_MODIFIED) {
                Some(Etat::Modifie)
            } else if s.contains(Status::WT_DELETED) {
                Some(Etat::Supprime)
            } else if s.contains(Status::WT_RENAMED) {
                Some(Etat::Renomme)
            } else {
                None
            };
            if index.is_some() || arbre.is_some() {
                out.push(Fichier {
                    chemin: e.path().unwrap_or("?").to_string(),
                    index,
                    arbre,
                });
            }
        }
        Ok(out)
    }

    /// Diff d'un fichier : `indexe` = HEAD contre index, sinon index contre dossier de travail.
    pub fn diff(&self, chemin: &str, indexe: bool) -> Resultat<String> {
        let mut opts = DiffOptions::new();
        opts.pathspec(chemin);
        let diff = if indexe {
            let tree = self.repo.head().ok().and_then(|h| h.peel_to_tree().ok());
            self.repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut opts))?
        } else {
            opts.include_untracked(true).show_untracked_content(true);
            self.repo.diff_index_to_workdir(None, Some(&mut opts))?
        };
        let mut texte = String::new();
        diff.print(DiffFormat::Patch, |_, _, l| {
            if matches!(l.origin(), '+' | '-' | ' ') {
                texte.push(l.origin());
            }
            texte.push_str(&String::from_utf8_lossy(l.content()));
            true
        })?;
        Ok(texte)
    }

    pub fn indexer(&self, chemin: &str) -> Resultat<()> {
        let mut index = self.repo.index()?;
        let p = Path::new(chemin);
        let existe = self.repo.workdir().is_some_and(|w| w.join(p).exists());
        if existe {
            index.add_path(p)?;
        } else {
            index.remove_path(p)?;
        }
        index.write()
    }

    pub fn desindexer(&self, chemin: &str) -> Resultat<()> {
        match self.repo.head().ok().and_then(|h| h.peel(git2::ObjectType::Commit).ok()) {
            Some(commit) => self.repo.reset_default(Some(&commit), [chemin]),
            None => {
                let mut index = self.repo.index()?;
                index.remove_path(Path::new(chemin))?;
                index.write()
            }
        }
    }

    pub fn commiter(&self, message: &str) -> Resultat<String> {
        let sig = self.repo.signature()?;
        let mut index = self.repo.index()?;
        let tree = self.repo.find_tree(index.write_tree()?)?;
        let parent = self.repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        let parents: Vec<_> = parent.iter().collect();
        let id = self.repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)?;
        Ok(id.to_string())
    }

    pub fn branches(&self) -> Resultat<Vec<Branche>> {
        let courante = self.branche_courante();
        let mut out = Vec::new();
        for b in self.repo.branches(Some(BranchType::Local))? {
            let (b, _) = b?;
            if let Some(nom) = b.name()? {
                out.push(Branche { nom: nom.into(), courante: courante.as_deref() == Some(nom) });
            }
        }
        Ok(out)
    }

    pub fn creer_branche(&self, nom: &str) -> Resultat<()> {
        let commit = self.repo.head()?.peel_to_commit()?;
        self.repo.branch(nom, &commit, false)?;
        Ok(())
    }

    /// Bascule sur une branche locale ; refuse d'ecraser des modifications (mode sur).
    pub fn changer_branche(&self, nom: &str) -> Resultat<()> {
        let refname = format!("refs/heads/{nom}");
        let obj = self.repo.revparse_single(&refname)?;
        self.repo.checkout_tree(&obj, Some(CheckoutBuilder::new().safe()))?;
        self.repo.set_head(&refname)
    }

    pub fn historique(&self, max: usize) -> Resultat<Vec<Commit>> {
        let mut walk = self.repo.revwalk()?;
        walk.set_sorting(Sort::TIME)?;
        walk.push_head()?;
        let mut out = Vec::new();
        for id in walk.take(max) {
            let c = self.repo.find_commit(id?)?;
            out.push(Commit {
                id: c.id().to_string()[..7].to_string(),
                auteur: c.author().name().unwrap_or("?").to_string(),
                titre: c.summary().unwrap_or("").to_string(),
                date: c.time().seconds(),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn depot_test() -> (tempfile::TempDir, Depot) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "Test").unwrap();
        cfg.set_str("user.email", "t@example.com").unwrap();
        (dir, Depot { repo })
    }

    #[test]
    fn cycle_complet() {
        let (dir, d) = depot_test();
        fs::write(dir.path().join("a.txt"), "un\n").unwrap();

        let s = d.statut().unwrap();
        assert_eq!(s, vec![Fichier { chemin: "a.txt".into(), index: None, arbre: Some(Etat::Nouveau) }]);
        assert!(d.diff("a.txt", false).unwrap().contains("+un"));

        d.indexer("a.txt").unwrap();
        assert_eq!(d.statut().unwrap()[0].index, Some(Etat::Nouveau));
        d.desindexer("a.txt").unwrap();
        assert_eq!(d.statut().unwrap()[0].index, None);
        d.indexer("a.txt").unwrap();

        d.commiter("feat: premier").unwrap();
        assert!(d.statut().unwrap().is_empty());
        assert_eq!(d.historique(10).unwrap()[0].titre, "feat: premier");

        fs::write(dir.path().join("a.txt"), "deux\n").unwrap();
        let diff = d.diff("a.txt", false).unwrap();
        assert!(diff.contains("-un") && diff.contains("+deux"));
        d.desindexer("a.txt").unwrap();
        d.indexer("a.txt").unwrap();
        assert!(d.diff("a.txt", true).unwrap().contains("+deux"));
        d.commiter("fix: deuxieme").unwrap();
        assert_eq!(d.historique(10).unwrap().len(), 2);
    }

    #[test]
    fn branches() {
        let (dir, d) = depot_test();
        fs::write(dir.path().join("a.txt"), "x").unwrap();
        d.indexer("a.txt").unwrap();
        d.commiter("chore: init").unwrap();
        d.creer_branche("dev").unwrap();
        d.changer_branche("dev").unwrap();
        assert_eq!(d.branche_courante().as_deref(), Some("dev"));
        let b = d.branches().unwrap();
        assert_eq!(b.len(), 2);
        assert!(b.iter().any(|b| b.nom == "dev" && b.courante));
    }
}

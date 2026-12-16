use ferrogit::Depot;

fn main() -> Result<(), git2::Error> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| "statut".into());
    let d = Depot::ouvrir(args.next().unwrap_or_else(|| ".".into()))?;
    match cmd.as_str() {
        "log" => {
            for c in d.historique(20)? {
                println!("{} {} {}", c.id, c.auteur, c.titre);
            }
        }
        "branches" => {
            for b in d.branches()? {
                println!("{} {}", if b.courante { "*" } else { " " }, b.nom);
            }
        }
        _ => {
            println!("branche : {}", d.branche_courante().unwrap_or_default());
            for f in d.statut()? {
                println!("{:?} / {:?}  {}", f.index, f.arbre, f.chemin);
            }
        }
    }
    Ok(())
}

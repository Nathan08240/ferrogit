use git2::{Repository, StatusOptions};

fn main() -> Result<(), git2::Error> {
    let path = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let repo = Repository::open(path)?;
    let head = repo.head()?;
    println!("branche : {}", head.shorthand().unwrap_or("?"));
    let mut opts = StatusOptions::new();
    opts.include_untracked(true);
    for e in repo.statuses(Some(&mut opts))?.iter() {
        println!("{:?} {}", e.status(), e.path().unwrap_or("?"));
    }
    Ok(())
}

//! `levers detect-packages`: the distinct packages a set of paths spans.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cmd::die;
use crate::discovery::{find_package_levers, find_repo_root, owning_folder, resolve};

pub fn run(paths: &[PathBuf], repo_root: Option<&Path>) -> ExitCode {
    let root = match repo_root {
        Some(r) => resolve(r),
        None => match find_repo_root(&resolve(&paths[0])) {
            Some(r) => r,
            None => {
                return die(
                    format_args!(
                        "could not find repo root for {}. Pass --repo-root to override.",
                        paths[0].display()
                    ),
                    1,
                );
            }
        },
    };

    let mut seen: Vec<String> = Vec::new();
    for p in paths {
        let pkg = match find_package_levers(&resolve(p), &root) {
            Ok(pkg) => pkg,
            Err(e) => return die(e, 1),
        };
        let Some(pkg) = pkg else { continue };
        let folder = resolve(&owning_folder(&pkg));
        let rel = folder
            .strip_prefix(&root)
            .unwrap_or(&folder)
            .display()
            .to_string();
        if !seen.contains(&rel) {
            seen.push(rel);
        }
    }
    seen.sort();
    for rel in seen {
        println!("{rel}");
    }
    ExitCode::SUCCESS
}

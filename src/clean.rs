//! Todo lo que destruye algo pasa por este archivo.

use crate::find::{Action, Item, docker_program};
use crate::{mac, rules};
use rayon::prelude::*;
use std::io;
use std::path::{Path, PathBuf};

pub fn clean(item: &Item, home: &Path, in_use: &[PathBuf]) -> Result<(), String> {
    // Si no avisaba nada al elegirlo pero alguien empezó a trabajar ahí, no se toca.
    let project = item.idle_days.and(item.paths.first()).and_then(|p| p.parent());
    if item.warning.is_none() && project.is_some_and(|project| in_use.iter().any(|folder| folder.starts_with(project))) {
        return Err("Un programa empezó a trabajar ahí".into());
    }
    match &item.action {
        Action::Delete => item.paths.iter().try_for_each(|path| delete(path, home)),
        Action::Trash => item.paths.iter().try_for_each(|path| trash(path, home)),
        Action::EmptyTrash => empty(&home.join(".Trash")).map_err(explain),
        Action::Simulator(id) => mac::run("/usr/bin/xcrun", &["simctl", "erase", id]).map(drop).ok_or("Xcode no pudo borrarlo".into()),
        Action::Docker => {
            let program = docker_program().ok_or("No encontré Docker")?;
            let prune = |kind| mac::run(program, &[kind, "prune", "-af"]).map(drop);
            prune("builder").and_then(|()| prune("image")).ok_or("Docker no respondió. Revisa que esté abierto".into())
        }
    }
}

/// Para siempre, y solo lo que las reglas reconocen en este mismo momento.
pub fn delete(path: &Path, home: &Path) -> Result<(), String> {
    if !rules::cleanable(path, home) {
        return Err("Cambió desde el análisis. Vuelve a analizar".into());
    }
    remove(path).map_err(explain)
}

pub fn trash(path: &Path, home: &Path) -> Result<(), String> {
    match rules::protected(path, home) {
        Some(reason) => Err(reason.into()),
        None => mac::trash(path),
    }
}

/// Borra en paralelo. No sigue enlaces simbólicos: quita el enlace y deja intacto su destino.
fn remove(path: &Path) -> io::Result<()> {
    if path.symlink_metadata()?.is_dir() {
        empty(path)?;
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    }
}

fn empty(folder: &Path) -> io::Result<()> {
    let entries = std::fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
    entries.par_iter().try_for_each(|entry| remove(&entry.path()))
}

fn explain(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "macOS no dio permiso para borrarlo".into(),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn borra_lo_regenerable_y_respeta_el_resto() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for path in ["DEV/web/node_modules/a/b/c", "DEV/web/src", "Documents"] {
            fs::create_dir_all(home.join(path)).unwrap();
        }
        for path in ["DEV/web/package.json", "DEV/web/src/main.ts", "DEV/web/node_modules/a/b/c/x", "Documents/tesis.txt"] {
            fs::write(home.join(path), "x").unwrap();
        }
        std::os::unix::fs::symlink(home.join("Documents"), home.join("DEV/web/node_modules/enlace")).unwrap();

        assert!(delete(&home.join("DEV/web"), &home).is_err());
        assert!(delete(&home.join("DEV/web/src"), &home).is_err());
        assert_eq!(delete(&home.join("DEV/web/node_modules"), &home), Ok(()));

        assert!(!home.join("DEV/web/node_modules").exists());
        assert!(home.join("DEV/web/src/main.ts").exists());
        assert!(home.join("Documents/tesis.txt").exists());
    }

    #[test]
    fn no_borra_si_el_proyecto_cambio_despues_del_analisis() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        fs::create_dir_all(home.join("DEV/web/node_modules/a")).unwrap();

        assert!(delete(&home.join("DEV/web/node_modules"), &home).is_err());
        assert!(home.join("DEV/web/node_modules/a").exists());
        assert!(trash(&home, &home).is_err());
    }
}

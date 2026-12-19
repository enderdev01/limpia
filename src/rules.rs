//! Qué se puede borrar y con qué prueba. El escaneo propone con estas reglas y el borrado las vuelve a comprobar.

use std::path::{Path, PathBuf};

pub struct Artifact {
    pub folders: &'static [&'static str],
    pub label: &'static str,
    pub restore: &'static str,
    /// Basta uno, junto a la carpeta. Un `*` inicial compara solo el final del nombre.
    pub proofs: &'static [&'static str],
}

/// Carpetas que cada herramienta vuelve a crear. Lista contrastada con la de `kondo`.
pub const ARTIFACTS: &[Artifact] = &[
    Artifact { folders: &["node_modules"], label: "node_modules", restore: "Vuelve con npm install", proofs: &["package.json"] },
    Artifact {
        folders: &[".next", ".nuxt", ".svelte-kit", ".turbo", ".parcel-cache", ".angular", ".astro"],
        label: ".next y similares",
        restore: "Se crea al compilar la web",
        proofs: &["package.json"],
    },
    Artifact { folders: &["target"], label: "target", restore: "Vuelve con cargo build o mvn package", proofs: &["Cargo.toml", "pom.xml"] },
    Artifact {
        folders: &["Library"],
        label: "Library de Unity",
        restore: "Unity la importa al abrir el proyecto; puede tardar",
        proofs: &["ProjectSettings/ProjectVersion.txt"],
    },
    Artifact {
        folders: &["bin", "obj"],
        label: "bin y obj de .NET",
        restore: "Vuelve con dotnet build",
        proofs: &["obj/project.assets.json"],
    },
    Artifact {
        folders: &["build", ".gradle"],
        label: "build de Gradle",
        restore: "Vuelve con gradle build",
        proofs: &["build.gradle", "build.gradle.kts"],
    },
    Artifact {
        folders: &[".dart_tool", "build"],
        label: "build de Flutter",
        restore: "Vuelve con flutter pub get",
        proofs: &["pubspec.yaml"],
    },
    Artifact { folders: &["Pods"], label: "Pods de iOS", restore: "Vuelve con pod install", proofs: &["Podfile.lock"] },
    Artifact {
        folders: &[".venv", "venv"],
        label: "Entornos de Python",
        restore: "Vuelve con pip install",
        proofs: &["requirements.txt", "pyproject.toml", "Pipfile"],
    },
    Artifact { folders: &["vendor"], label: "vendor de PHP", restore: "Vuelve con composer install", proofs: &["composer.lock"] },
    Artifact { folders: &[".godot"], label: "Caché de Godot", restore: "Godot la crea al abrir", proofs: &["project.godot"] },
    Artifact {
        folders: &["Intermediate", "DerivedDataCache"],
        label: "Caché de Unreal",
        restore: "Unreal la crea al abrir",
        proofs: &["*.uproject"],
    },
];

pub fn artifact(path: &Path) -> Option<u8> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?;
    // Los plugins y temas de WordPress se instalan con sus dependencias dentro: sin ellas dejan de funcionar.
    if !ARTIFACTS.iter().any(|a| a.folders.contains(&name)) || path.iter().any(|p| p == "wp-content") {
        return None;
    }
    ARTIFACTS.iter().position(|a| a.folders.contains(&name) && a.proofs.iter().any(|proof| proven(parent, proof))).map(|index| index as u8)
}

fn proven(parent: &Path, proof: &str) -> bool {
    match proof.strip_prefix('*') {
        Some(ending) => {
            std::fs::read_dir(parent).into_iter().flatten().flatten().any(|entry| entry.file_name().to_string_lossy().ends_with(ending))
        }
        None => parent.join(proof).is_file(),
    }
}

pub struct ToolCache {
    pub path: &'static str,
    pub title: &'static str,
    pub restore: &'static str,
    pub suggested: bool,
}

const fn cache(path: &'static str, title: &'static str, restore: &'static str, suggested: bool) -> ToolCache {
    ToolCache { path, title, restore, suggested }
}

const DOWNLOADS: &str = "Se descarga otra vez al instalar";

pub const TOOL_CACHES: &[ToolCache] = &[
    cache(".npm/_npx", "npx", "Se descarga otra vez al usar npx", true),
    cache(".npm/_cacache", "npm", DOWNLOADS, true),
    cache("Library/pnpm/store", "pnpm, almacén", DOWNLOADS, true),
    cache("Library/Caches/pnpm", "pnpm, caché", DOWNLOADS, true),
    cache("Library/Caches/Yarn", "Yarn", DOWNLOADS, true),
    cache(".bun/install/cache", "Bun", DOWNLOADS, true),
    cache(".gradle/caches", "Gradle", "La próxima compilación tardará más", true),
    cache(".cargo/registry", "Cargo", "Se descarga otra vez al compilar", true),
    cache(".cache/uv", "uv", DOWNLOADS, true),
    cache("Library/Caches/pip", "pip", DOWNLOADS, true),
    cache("Library/Caches/go-build", "Go", "La próxima compilación tardará más", true),
    cache("Library/Caches/Homebrew", "Homebrew", "Instaladores ya usados", true),
    cache("Library/Caches/CocoaPods", "CocoaPods", DOWNLOADS, true),
    cache("Library/Caches/electron", "Electron", DOWNLOADS, true),
    cache("Library/Caches/node-gyp", "node-gyp", DOWNLOADS, true),
    cache("Library/Developer/Xcode/DerivedData", "Xcode, DerivedData", "La próxima compilación tardará más", true),
    cache("Library/Developer/Xcode/iOS DeviceSupport", "Xcode, soporte de dispositivos", "Se copia otra vez al conectar el iPhone", false),
    cache("Library/Caches/ms-playwright", "Navegadores de Playwright", "Requiere npx playwright install", false),
];

/// Cachés que Chromium y Electron crean dentro de «Application Support», junto a los datos del usuario.
const CHROMIUM_CACHES: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "CachedData",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GrShaderCache",
    "GraphiteDawnCache",
    "ShaderCache",
    "CachedExtensionVSIXs",
];
const CHROMIUM_PROOFS: &[&str] = &["Local State", "Preferences", "Local Storage", "Code Cache", "GPUCache"];

pub const COOKIE_FILES: &[&str] = &["Cookies", "Cookies-journal", "cookies.sqlite", "cookies.sqlite-wal", "Cookies.binarycookies"];

/// Navegador, identificador, carpeta de perfiles y, si la tiene, carpeta de cookies dentro de cada perfil.
pub const BROWSERS: &[(&str, &str, &str)] = &[
    ("Google Chrome", "com.google.Chrome", "Library/Application Support/Google/Chrome"),
    ("Brave", "com.brave.Browser", "Library/Application Support/BraveSoftware/Brave-Browser"),
    ("Microsoft Edge", "com.microsoft.edgemac", "Library/Application Support/Microsoft Edge"),
    ("Firefox", "org.mozilla.firefox", "Library/Application Support/Firefox/Profiles"),
    ("Safari", "com.apple.Safari", "Library/Containers/com.apple.Safari/Data/Library"),
];

/// Carpetas de `home` donde se buscan proyectos: ni ocultas ni de las apps.
pub fn may_hold_projects(name: &str) -> bool {
    !name.starts_with('.') && !matches!(name, "Library" | "Applications")
}

/// Lo único que se borra sin pasar por la Papelera. Se comprueba al proponer y otra vez justo antes de borrar.
pub fn cleanable(path: &Path, home: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(home) else { return false };
    // Un enlace simbólico en cualquier parte de la ruta llevaría a otro sitio.
    if path.canonicalize().ok().as_deref() != Some(path) {
        return false;
    }
    let Some(parts) = relative.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>() else { return false };
    let (Some(first), Some(name)) = (parts.first(), parts.last()) else { return false };

    if may_hold_projects(first) {
        return !parts.iter().any(|p| p.ends_with(".app")) && artifact(path).is_some();
    }
    if TOOL_CACHES.iter().any(|c| relative == Path::new(c.path)) {
        return true;
    }
    if COOKIE_FILES.contains(name) {
        return BROWSERS.iter().any(|(_, _, folder)| relative.starts_with(folder));
    }
    match parts.as_slice() {
        ["Library", "Logs", _] => true,
        ["Library", "Caches", owner] => !from_apple(owner),
        ["Library", "Containers", owner, "Data", "Library", "Caches"] => !from_apple(owner),
        ["Library", "Application Support", _, .., name] if CHROMIUM_CACHES.contains(name) => {
            let parent = path.parent().unwrap();
            CHROMIUM_PROOFS.iter().any(|proof| proof != name && parent.join(proof).exists())
        }
        _ => false,
    }
}

fn from_apple(owner: &str) -> bool {
    owner.starts_with("com.apple.") || matches!(owner, "CloudKit" | "PassKit" | "FamilyCircle" | "askpermissiond")
}

/// Por qué no se puede mover a la Papelera, o nada si se puede.
pub fn protected(path: &Path, home: &Path) -> Option<&'static str> {
    if home.starts_with(path) {
        return Some("Contiene tu carpeta personal");
    }
    if path.canonicalize().ok().as_deref() != Some(path) {
        return Some("Es un enlace a otro lugar");
    }
    let Ok(relative) = path.strip_prefix(home) else {
        let app = path.parent() == Some(Path::new("/Applications")) && path.extension().is_some_and(|e| e == "app");
        let external = path.starts_with("/Volumes") && path.components().count() > 3;
        return (!app && !external).then_some("Es parte de macOS");
    };
    let mut parts = relative.iter().filter_map(|p| p.to_str());
    let (first, second, depth) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), relative.iter().count());
    let standard = ["Library", "Applications", "Desktop", "Documents", "Downloads", "Movies", "Music", "Pictures", "Public"];
    let secrets = [".ssh", ".gnupg", ".aws", ".kube"];
    let personal = [
        "Keychains",
        "Mobile Documents",
        "CloudStorage",
        "Mail",
        "Messages",
        "Accounts",
        "Calendars",
        "Preferences",
        "Safari",
        "Group Containers",
        "Passes",
    ];
    if depth == 1 && standard.contains(&first) {
        Some("macOS la necesita. Entra y elige qué borrar")
    } else if secrets.contains(&first) {
        Some("Guarda tus llaves y contraseñas")
    } else if first == "Library" && personal.contains(&second) {
        Some("Guarda datos que macOS no puede recuperar")
    } else if first == "Library" && depth == 2 {
        Some("La usan tus apps. Entra y elige qué borrar")
    } else {
        None
    }
}

pub fn home() -> PathBuf {
    // En compilación de prueba se puede apuntar a una carpeta personal de mentira.
    #[cfg(debug_assertions)]
    if let Some(fake) = std::env::var_os("LIMPIA_HOME") {
        return PathBuf::from(fake).canonicalize().expect("LIMPIA_HOME no existe");
    }
    std::env::home_dir().expect("el usuario no tiene carpeta personal")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn file(home: &Path, path: &str) {
        let path = home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    #[test]
    fn solo_se_borra_lo_que_prueba_ser_regenerable() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for path in [
            "DEV/web/package.json",
            "DEV/web/node_modules/a/x",
            "DEV/web/.next/x",
            "DEV/web/src/x",
            "DEV/suelto/node_modules/x",
            "DEV/api/Cargo.toml",
            "DEV/api/target/x",
            "DEV/docs/target/x",
            "DEV/net/obj/project.assets.json",
            "DEV/net/bin/x",
            "DEV/scripts/bin/x",
            "DEV/juego/ProjectSettings/ProjectVersion.txt",
            "DEV/juego/Library/x",
            "DEV/wp/wp-content/plugins/p/composer.lock",
            "DEV/wp/wp-content/plugins/p/vendor/x",
            "DEV/Cosa.app/Contents/package.json",
            "DEV/Cosa.app/Contents/node_modules/x",
            "Library/Caches/com.spotify.client/x",
            "Library/Caches/com.apple.Safari/x",
            "Library/Logs/app/x",
            "Library/Application Support/Cursor/Cache/x",
            "Library/Application Support/Cursor/Preferences",
            "Library/Application Support/Cursor/User/x",
            "Library/Application Support/Otra/Cache/x",
            "Library/Application Support/Google/Chrome/Default/Cookies",
            "Library/Application Support/Otra/Cookies",
            ".npm/_npx/x",
            ".npm/otra/x",
            ".nvm/package.json",
            ".nvm/node_modules/x",
            "Documents/tesis/x",
        ] {
            file(&home, path);
        }
        let yes = [
            "DEV/web/node_modules",
            "DEV/web/.next",
            "DEV/api/target",
            "DEV/net/obj",
            "DEV/net/bin",
            "DEV/juego/Library",
            "Library/Caches/com.spotify.client",
            "Library/Logs/app",
            "Library/Application Support/Cursor/Cache",
            "Library/Application Support/Google/Chrome/Default/Cookies",
            ".npm/_npx",
        ];
        let no = [
            "",
            "DEV",
            "DEV/web",
            "DEV/web/src",
            "DEV/suelto/node_modules",
            "DEV/docs/target",
            "DEV/scripts/bin",
            "DEV/wp/wp-content/plugins/p/vendor",
            "DEV/Cosa.app/Contents/node_modules",
            "Library",
            "Library/Caches",
            "Library/Caches/com.apple.Safari",
            "Library/Logs",
            "Library/Application Support/Cursor",
            "Library/Application Support/Cursor/User",
            "Library/Application Support/Otra/Cache",
            "Library/Application Support/Otra/Cookies",
            ".npm",
            ".npm/otra",
            ".nvm/node_modules",
            "Documents/tesis",
            "DEV/../Documents/tesis",
            "DEV/web/no-existe",
        ];
        yes.iter().for_each(|p| assert!(cleanable(&home.join(p), &home), "debería poder borrar {p}"));
        no.iter().for_each(|p| assert!(!cleanable(&home.join(p), &home), "no debería poder borrar {p}"));
        assert!(!cleanable(Path::new("/"), &home) && !cleanable(Path::new("/System"), &home));
    }

    #[test]
    fn un_enlace_simbolico_nunca_se_borra() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        file(&home, "Documents/tesis/x");
        file(&home, "DEV/web/package.json");
        std::os::unix::fs::symlink(home.join("Documents/tesis"), home.join("DEV/web/node_modules")).unwrap();

        assert!(!cleanable(&home.join("DEV/web/node_modules"), &home));
        assert!(protected(&home.join("DEV/web/node_modules"), &home).is_some());
    }

    #[test]
    fn lo_importante_esta_protegido_de_la_papelera() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for path in
            [".ssh/id", "Library/Keychains/x", "Library/Caches/app/x", "Documents/tesis/x", "DEV/web/x", "Library/Mobile Documents/a/x"]
        {
            file(&home, path);
        }
        for path in [
            "",
            ".ssh",
            ".ssh/id",
            "Library",
            "Library/Keychains",
            "Library/Keychains/x",
            "Library/Caches",
            "Documents",
            "Library/Mobile Documents/a",
        ] {
            assert!(protected(&home.join(path), &home).is_some(), "debería proteger {path}");
        }
        for path in ["DEV", "DEV/web", "Documents/tesis", "Library/Caches/app"] {
            assert_eq!(protected(&home.join(path), &home), None, "{path}");
        }
        for path in ["/", "/System", "/Users", "/usr/bin", "/Applications", "/Volumes"] {
            assert!(protected(Path::new(path), &home).is_some(), "debería proteger {path}");
        }
    }
}

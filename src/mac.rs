//! Lo que solo macOS sabe: iconos, Papelera, apps abiertas, procesos y permisos.

use eframe::egui::ColorImage;
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext, NSWorkspace};
use objc2_foundation::{NSArray, NSFileManager, NSPoint, NSRect, NSSize, NSString, NSURL};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn url(path: &Path) -> objc2::rc::Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

pub fn trash(path: &Path) -> Result<(), String> {
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url(path), None)
        .map_err(|error| error.localizedDescription().to_string())
}

pub fn reveal(path: &Path) {
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url(path)]));
}

pub fn open(target: &str) {
    let _ = Command::new("/usr/bin/open").arg(target).spawn();
}

/// La app a la que pertenece una carpeta de caché, por identificador o por nombre.
pub fn app_for(owner: &str) -> Option<PathBuf> {
    let id = match owner {
        "Google" => "com.google.Chrome",
        "BraveSoftware" => "com.brave.Browser",
        "Code" => "com.microsoft.VSCode",
        _ => [".ShipIt", ".helper", ".Updater"].iter().find_map(|s| owner.strip_suffix(s)).unwrap_or(owner),
    };
    if id.contains('.') {
        let found = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
        return found.path().map(|p| PathBuf::from(p.to_string()));
    }
    let app = Path::new("/Applications").join(id).with_extension("app");
    app.exists().then_some(app)
}

pub fn open_apps() -> HashSet<PathBuf> {
    let apps = NSWorkspace::sharedWorkspace().runningApplications();
    apps.iter().filter_map(|app| Some(PathBuf::from(app.bundleURL()?.path()?.to_string()))).collect()
}

/// Icono de una app o archivo, a 64 píxeles. Solo desde el hilo principal.
pub fn icon(path: &Path) -> Option<ColorImage> {
    const SIDE: usize = 64;
    let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path.to_string_lossy()));
    // SAFETY: con planos nulos AppKit reserva y conserva la memoria; se lee mientras `bitmap` vive y con su tamaño exacto.
    unsafe {
        let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            SIDE as isize,
            SIDE as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            (SIDE * 4) as isize,
            32,
        )?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        image.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(SIDE as f64, SIDE as f64)));
        NSGraphicsContext::restoreGraphicsState_class();
        let pixels = std::slice::from_raw_parts(bitmap.bitmapData(), SIDE * SIDE * 4);
        Some(ColorImage::from_rgba_premultiplied([SIDE, SIDE], pixels))
    }
}

/// Apps abiertas y cómo se muestran: con ventana, solo en la barra de menús o de fondo.
pub fn running_apps() -> Vec<crate::usage::Running> {
    use crate::usage::{Kind, Running};
    use objc2_app_kit::NSApplicationActivationPolicy as Policy;
    let apps = NSWorkspace::sharedWorkspace().runningApplications();
    apps.iter()
        .filter_map(|app| {
            let kind = match app.activationPolicy() {
                Policy::Regular => Kind::Window,
                Policy::Accessory => Kind::MenuBar,
                _ => Kind::Background,
            };
            let bundle = PathBuf::from(app.bundleURL()?.path()?.to_string());
            let name =
                app.localizedName().map_or_else(|| bundle.file_stem()?.to_string_lossy().into_owned().into(), |n| Some(n.to_string()))?;
            Some(Running { bundle, name, kind, pid: app.processIdentifier() })
        })
        .collect()
}

/// Le pide a la app que salga, como «Salir» de su menú: puede preguntar si guardar.
pub fn quit(pid: i32) -> bool {
    objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|app| app.terminate())
}

/// Ajuste «Reducir movimiento» de macOS.
pub fn reduced_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Con «Acceso total al disco» macOS deja leer su propia base de permisos.
pub fn has_full_access() -> bool {
    std::fs::File::open("/Library/Application Support/com.apple.TCC/TCC.db").is_ok()
}

pub fn run(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Qué carpetas están usando los programas abiertos.
pub struct Processes {
    folders: Vec<PathBuf>,
    commands: String,
}

impl Processes {
    /// Puede tardar segundos si el sistema tiene procesos en memoria virtual.
    pub fn now() -> Self {
        Self { folders: working_folders(), commands: run("/bin/ps", &["-axww", "-o", "command="]).unwrap_or_default() }
    }

    /// Un proceso trabaja dentro de `project`, o su orden menciona algo dentro de `path`.
    pub fn use_any(&self, path: &Path, project: &Path) -> bool {
        self.folders.iter().any(|f| f.starts_with(project)) || self.commands.contains(&format!("{}/", path.display()))
    }
}

/// Carpeta de trabajo de cada proceso abierto.
pub fn working_folders() -> Vec<PathBuf> {
    let mut pids = vec![0i32; 16_384];
    // SAFETY: se pasa el tamaño en bytes de `pids`; el núcleo devuelve cuántos escribió.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
    pids.truncate(count.max(0) as usize);
    pids.into_iter().filter_map(working_folder).collect()
}

fn working_folder(pid: i32) -> Option<PathBuf> {
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
    // SAFETY: la estructura es de datos simples y se informa su tamaño; solo se usa si se llenó entera.
    let info = unsafe {
        let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
        if libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut info).cast(), size) != size {
            return None;
        }
        info
    };
    let path: Vec<u8> = info.pvi_cdir.vip_path.iter().flatten().map(|&c| c as u8).take_while(|&c| c != 0).collect();
    (path.len() > 1).then(|| PathBuf::from(String::from_utf8_lossy(&path).into_owned()))
}

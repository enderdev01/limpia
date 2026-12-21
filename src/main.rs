mod app;
mod clean;
mod find;
mod icons;
mod mac;
mod rules;
mod scan;
mod theme;
mod treemap;
mod usage;
mod widgets;

fn main() -> eframe::Result {
    scan::never_download();
    // Las carpetas muy anidadas reparten trabajo dentro de trabajo y gastan pila.
    let _ = rayon::ThreadPoolBuilder::new().stack_size(16 << 20).build_global();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([860.0, 560.0])
            .with_title("Limpia")
            // Vacío a propósito: sin esto eframe pone su logo en el Dock en lugar del icono del .app.
            .with_icon(eframe::egui::IconData::default())
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        ..Default::default()
    };
    eframe::run_native("Limpia", options, Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx)))))
}

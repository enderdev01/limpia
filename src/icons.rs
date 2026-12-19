//! Line icons drawn with the painter on a 24-point grid, one stroke weight,
//! so the app needs no icon font.

use eframe::egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2, epaint::PathShape};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Home,
    Map,
    Code,
    Trash,
    Disk,
    Folder,
    File,
    Check,
    Warning,
    Back,
    Pulse,
    Chip,
    Apps,
    Down,
    Right,
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let k = rect.width() / 24.0;
    let p = |x: f32, y: f32| rect.min + Vec2::new(x, y) * k;
    let stroke = Stroke::new(1.6 * k.max(0.75), color);
    let line = |pts: &[(f32, f32)]| {
        let points: Vec<Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        // Round joins and caps: a dot on every vertex.
        for q in &points {
            painter.circle_filled(*q, stroke.width / 2.0, color);
        }
        painter.add(PathShape::line(points, stroke));
    };
    let closed = |pts: &[(f32, f32)]| {
        let points: Vec<Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        for q in &points {
            painter.circle_filled(*q, stroke.width / 2.0, color);
        }
        painter.add(PathShape::closed_line(points, stroke));
    };
    let dot = |x: f32, y: f32| painter.circle_filled(p(x, y), 1.2 * k, color);
    match icon {
        Icon::Home => {
            line(&[(3.5, 11.5), (12.0, 4.0), (20.5, 11.5)]);
            line(&[(6.0, 9.5), (6.0, 20.0), (18.0, 20.0), (18.0, 9.5)]);
        }
        Icon::Map => {
            closed(&[(4.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0)]);
            line(&[(12.5, 4.0), (12.5, 20.0)]);
            line(&[(12.5, 11.0), (20.0, 11.0)]);
        }
        Icon::Code => {
            line(&[(8.5, 7.0), (3.5, 12.0), (8.5, 17.0)]);
            line(&[(15.5, 7.0), (20.5, 12.0), (15.5, 17.0)]);
        }
        Icon::Trash => {
            line(&[(4.5, 6.5), (19.5, 6.5)]);
            line(&[(9.0, 6.5), (9.0, 4.0), (15.0, 4.0), (15.0, 6.5)]);
            line(&[(6.5, 6.5), (7.5, 20.0), (16.5, 20.0), (17.5, 6.5)]);
        }
        Icon::Disk => {
            closed(&[(6.0, 5.0), (18.0, 5.0), (21.0, 14.0), (21.0, 19.0), (3.0, 19.0), (3.0, 14.0)]);
            line(&[(3.0, 14.0), (21.0, 14.0)]);
            dot(17.5, 16.6);
        }
        Icon::Folder => closed(&[(3.5, 6.0), (9.5, 6.0), (11.5, 8.5), (20.5, 8.5), (20.5, 19.0), (3.5, 19.0)]),
        Icon::Pulse => line(&[(3.0, 12.5), (7.5, 12.5), (10.0, 6.0), (14.0, 18.5), (16.5, 12.5), (21.0, 12.5)]),
        Icon::Chip => {
            closed(&[(7.0, 7.0), (17.0, 7.0), (17.0, 17.0), (7.0, 17.0)]);
            for x in [10.0, 14.0] {
                line(&[(x, 3.5), (x, 7.0)]);
                line(&[(x, 17.0), (x, 20.5)]);
                line(&[(3.5, x), (7.0, x)]);
                line(&[(17.0, x), (20.5, x)]);
            }
        }
        Icon::Apps => {
            for (x, y) in [(4.5, 4.5), (13.5, 4.5), (4.5, 13.5), (13.5, 13.5)] {
                closed(&[(x, y), (x + 6.0, y), (x + 6.0, y + 6.0), (x, y + 6.0)]);
            }
        }
        Icon::Back => line(&[(14.5, 6.0), (8.5, 12.0), (14.5, 18.0)]),
        Icon::Down => line(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]),
        Icon::Right => line(&[(10.0, 7.0), (15.0, 12.0), (10.0, 17.0)]),
        Icon::File => {
            closed(&[(6.0, 3.5), (14.0, 3.5), (18.5, 8.0), (18.5, 20.5), (6.0, 20.5)]);
            line(&[(14.0, 3.5), (14.0, 8.0), (18.5, 8.0)]);
        }
        Icon::Check => line(&[(5.0, 12.5), (10.0, 17.0), (19.0, 7.5)]),
        Icon::Warning => {
            closed(&[(12.0, 4.0), (21.0, 19.5), (3.0, 19.5)]);
            line(&[(12.0, 10.0), (12.0, 14.0)]);
            dot(12.0, 16.8);
        }
    }
}

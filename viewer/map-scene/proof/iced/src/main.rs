use std::sync::Once;

use gosanja_viewer_map_scene::{
    Camera, CompoundDirection, CompoundInput, CompoundItem, CompoundScene, CompoundView, Palette,
    Theme,
};
use iced::widget::{Canvas, canvas};
use iced::{Color, Element, Pixels, Point, Rectangle, Renderer, Size, mouse};

fn main() -> iced::Result {
    iced::application(Proof::new, |_: &mut Proof, (): ()| {}, Proof::view)
        .title("Gosanja shared map scene")
        .window_size(Size::new(750.0, 440.0))
        .run()
}

struct Proof {
    scene: CompoundScene,
    palette: Palette,
}

impl Proof {
    fn new() -> Self {
        let theme = match std::env::var("GOSANJA_MAP_THEME").as_deref() {
            Ok("catppuccin") => Theme::Catppuccin,
            Ok("dracula") => Theme::Dracula,
            _ => Theme::TokyoNight,
        };
        let items = [
            (1, None, "adapters"),
            (2, Some(1), "Rust adapter"),
            (3, Some(1), "Go adapter"),
            (4, None, "crates"),
            (5, Some(4), "core"),
            (6, Some(4), "schema"),
        ]
        .into_iter()
        .map(|(id, parent, label)| CompoundItem {
            id,
            parent,
            container: parent.is_none(),
            rank: 0,
            ordinal: id,
            label: label.into(),
            kind: if parent.is_none() {
                "directory"
            } else {
                "module"
            }
            .into(),
            language: String::new(),
            width: None,
            files: 0,
            definitions: 0,
        })
        .collect();
        let directions = [(1, 2, 5, 13), (2, 3, 5, 8), (3, 5, 6, 32)]
            .into_iter()
            .map(|(id, from, to, count)| CompoundDirection {
                id,
                from,
                to,
                count,
                style_group: 0,
            })
            .collect();
        Self {
            scene: CompoundScene::layout(CompoundInput {
                items,
                directions,
                ..CompoundInput::default()
            })
            .expect("known proof scene"),
            palette: theme.palette(),
        }
    }

    fn view(&self) -> Element<'_, ()> {
        Canvas::new(self)
            .width(iced::Fill)
            .height(iced::Fill)
            .into()
    }
}

impl canvas::Program<()> for &Proof {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        static FIRST_FRAME: Once = Once::new();
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), color(self.palette.background));
        let mut view = CompoundView::default();
        view.fit(
            &self.scene,
            [f64::from(bounds.width), f64::from(bounds.height)],
        );
        let camera = view.camera();
        for group in self.scene.items().iter().filter(|item| item.item.container) {
            let origin = at(camera, group.bounds.min);
            frame.stroke_rectangle(
                origin,
                scaled(camera, group.bounds.size()),
                canvas::Stroke::default().with_color(color(self.palette.border)),
            );
            frame.fill_text(canvas::Text {
                content: group.item.label.clone(),
                position: Point::new(origin.x + 8.0, origin.y + 4.0),
                color: color(self.palette.text),
                size: Pixels(13.0),
                ..canvas::Text::default()
            });
        }
        for stroke in self.scene.strokes() {
            let path = canvas::Path::new(|path| {
                path.move_to(at(camera, stroke.from));
                if let Some(control) = stroke.control {
                    path.quadratic_curve_to(at(camera, control), at(camera, stroke.to));
                } else {
                    path.line_to(at(camera, stroke.to));
                }
            });
            let shared = stroke.members.len() > 1;
            let ink = if shared {
                self.palette.selection
            } else {
                self.palette.edge
            };
            frame.stroke(
                &path,
                canvas::Stroke::default()
                    .with_width(if shared { 2.0 } else { 1.4 })
                    .with_color(color(ink)),
            );
        }
        for head in self.scene.arrivals() {
            let [tip, left, right] = head.triangle().map(|point| at(camera, point));
            let path = canvas::Path::new(|path| {
                path.move_to(tip);
                path.line_to(left);
                path.line_to(right);
                path.close();
            });
            let ink = if head.members.len() > 1 {
                self.palette.selection
            } else {
                self.palette.edge
            };
            frame.fill(&path, color(ink));
        }
        for card in self
            .scene
            .items()
            .iter()
            .filter(|item| !item.item.container)
        {
            let position = at(camera, card.bounds.min);
            let size = scaled(camera, card.bounds.size());
            frame.fill_rectangle(position, size, color(self.palette.card));
            frame.stroke_rectangle(
                position,
                size,
                canvas::Stroke::default().with_color(color(self.palette.border)),
            );
            frame.fill_text(canvas::Text {
                content: card.item.label.clone(),
                position: Point::new(position.x + 7.0, position.y + 5.0),
                color: color(self.palette.text),
                size: Pixels(12.0),
                ..canvas::Text::default()
            });
        }
        for route in self.scene.routes() {
            if let Some(label) = route.label {
                let origin = at(camera, label.bounds.min);
                frame.fill_rectangle(
                    origin,
                    scaled(camera, label.bounds.size()),
                    color(self.palette.card),
                );
                frame.fill_text(canvas::Text {
                    content: route.direction.count.to_string(),
                    position: Point::new(origin.x + 4.0, origin.y + 2.0),
                    color: color(self.palette.text),
                    size: Pixels(10.0),
                    ..canvas::Text::default()
                });
            }
        }
        FIRST_FRAME.call_once(|| {
            let groups = self
                .scene
                .items()
                .iter()
                .filter(|item| item.item.container)
                .count();
            let shared = self
                .scene
                .strokes()
                .iter()
                .filter(|stroke| stroke.members.len() > 1)
                .count();
            println!(
                "Iced painted {} containers, {} cards, {} shared strokes and {} arrival heads",
                groups,
                self.scene.items().len() - groups,
                shared,
                self.scene.arrivals().len()
            );
        });
        vec![frame.into_geometry()]
    }
}

fn at(camera: Camera, point: [f64; 2]) -> Point {
    let [x, y] = camera.viewport_point(point);
    Point::new(x as f32, y as f32)
}

fn scaled(camera: Camera, size: [f64; 2]) -> Size {
    let [width, height] = size.map(|extent| (extent * camera.zoom()) as f32);
    Size::new(width, height)
}

fn color([red, green, blue, alpha]: [u8; 4]) -> Color {
    Color::from_rgba8(red, green, blue, f32::from(alpha) / 255.0)
}

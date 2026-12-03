use std::sync::Once;

use gosanja_viewer_map_scene::{Camera, EdgeInput, NodeInput, Scene, Theme};
use iced::widget::{Canvas, canvas};
use iced::{Color, Element, Pixels, Point, Rectangle, Renderer, Size, mouse};

fn main() -> iced::Result {
    iced::application(Proof::new, |_: &mut Proof, (): ()| {}, Proof::view)
        .title("Gosanja shared map scene")
        .window_size(Size::new(750.0, 440.0))
        .run()
}

struct Proof {
    scene: Scene,
    palette: gosanja_viewer_map_scene::Palette,
}

impl Proof {
    fn new() -> Self {
        let theme = match std::env::var("GOSANJA_MAP_THEME").as_deref() {
            Ok("catppuccin") => Theme::Catppuccin,
            Ok("dracula") => Theme::Dracula,
            _ => Theme::TokyoNight,
        };
        let nodes = (0..24)
            .map(|id| NodeInput {
                id,
                rank: id % 4,
                ordinal: id / 4,
                label: format!("module/{id}"),
            })
            .collect();
        let edges = (0..18)
            .map(|id| {
                let rank = id % 3;
                EdgeInput {
                    id,
                    source: id / 3 * 4 + rank,
                    target: ((id / 3 + rank + 2) % 6) * 4 + rank + 1,
                    label: String::new(),
                }
            })
            .collect();
        Self {
            scene: Scene::layout(nodes, edges).unwrap(),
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
        let camera = Camera::default();
        let edges = canvas::Path::new(|path| {
            for connection in self.scene.connections() {
                let mut points = connection.points.iter().map(|&point| at(camera, point));
                if let Some(start) = points.next() {
                    path.move_to(start);
                    for point in points {
                        path.line_to(point);
                    }
                }
            }
        });
        frame.stroke(
            &edges,
            canvas::Stroke::default().with_color(color(self.palette.edge)),
        );
        for card in self.scene.cards() {
            let position = at(camera, card.origin);
            let size = Size::new(card.size[0] as f32, card.size[1] as f32);
            frame.fill_rectangle(position, size, color(self.palette.card));
            frame.stroke_rectangle(
                position,
                size,
                canvas::Stroke::default().with_color(color(self.palette.border)),
            );
            frame.fill_text(canvas::Text {
                content: card.node.label.clone(),
                position: Point::new(position.x + 7.0, position.y + 5.0),
                color: color(self.palette.text),
                size: Pixels(12.0),
                ..canvas::Text::default()
            });
        }
        FIRST_FRAME.call_once(|| {
            let first = &self.scene.cards()[0];
            println!(
                "Iced painted {} cards, {} edges, first ID {} at {:?}, background {:?}",
                self.scene.cards().len(),
                self.scene.connections().len(),
                first.node.id,
                first.origin,
                self.palette.background
            );
        });
        vec![frame.into_geometry()]
    }
}

fn at(camera: Camera, point: [f64; 2]) -> Point {
    let [x, y] = camera.viewport_point(point);
    Point::new(x as f32, y as f32)
}

fn color([red, green, blue, alpha]: [u8; 4]) -> Color {
    Color::from_rgba8(red, green, blue, f32::from(alpha) / 255.0)
}

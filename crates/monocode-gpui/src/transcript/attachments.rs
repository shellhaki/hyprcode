use super::*;
use gpui::{AnyElement, ImageSource};
use std::path::PathBuf;

#[derive(Clone)]
pub(crate) struct Attachment {
    name: SharedString,
    path: Option<PathBuf>,
    mime: SharedString,
    image: bool,
    data: Option<Arc<str>>,
}

impl Attachment {
    fn from_value(mut value: serde_json::Value) -> Self {
        let path = value["path"]
            .as_str()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        let name = value["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .or_else(|| path.as_ref()?.file_name()?.to_str().map(str::to_owned))
            .unwrap_or_else(|| "Image".into());
        let mime = value["mimeType"].as_str().unwrap_or("").to_owned();
        let image = value["kind"] == "image"
            || mime.starts_with("image/")
            || path
                .as_ref()
                .is_some_and(|path| monocode_core::composer::image_mime(path).is_some());
        let data = match value["data"].take() {
            serde_json::Value::String(data) if !data.is_empty() => Some(Arc::from(data)),
            _ => path
                .as_ref()
                .and_then(|path| path.to_str())
                .filter(|path| monocode_core::remote::attachments::is_attachment_source(path))
                .map(Arc::from),
        };
        Self {
            name: name.into(),
            path,
            mime: mime.into(),
            image,
            data,
        }
    }

    /// Everything a chip's size depends on. Embedded image data is skipped:
    /// it can be large, and chips have a fixed size.
    pub(super) fn hash_layout(&self, state: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        (&self.name, &self.path, &self.mime, self.image).hash(state);
    }

    pub(super) fn from_paths(paths: &[PathBuf]) -> Arc<[Self]> {
        let value = monocode_core::transcript::attachments::from_paths(paths);
        value
            .as_array()
            .into_iter()
            .flatten()
            .cloned()
            .map(Self::from_value)
            .collect()
    }
}

pub(crate) fn message(rows: &[Row], end: usize, text: &str) -> (Option<String>, Arc<[Attachment]>) {
    if let Some(manifest) = rows
        .get(end)
        .filter(|row| row.role == monocode_core::transcript::attachments::ROLE)
    {
        let files: Vec<serde_json::Value> =
            serde_json::from_str(&manifest.text).unwrap_or_default();
        return (
            None,
            files.into_iter().map(Attachment::from_value).collect(),
        );
    }
    let (body, paths) = monocode_core::transcript::attachments::legacy_tail(text);
    (
        (!paths.is_empty()).then(|| body.to_owned()),
        Attachment::from_paths(&paths),
    )
}

/// Where a chip's pixels come from: the transcript's embedded copy, or a file.
#[derive(Clone)]
pub(crate) enum Origin {
    Embedded(Arc<str>),
    Path(PathBuf),
}

impl Origin {
    fn of(file: &Attachment) -> Option<Self> {
        file.data
            .clone()
            .map(Self::Embedded)
            .or_else(|| file.path.clone().map(Self::Path))
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Embedded(a), Self::Embedded(b)) => {
                Arc::ptr_eq(a, b)
                    || (monocode_core::remote::attachments::is_attachment_source(b) && a == b)
            }
            (Self::Path(a), Self::Path(b)) => a == b,
            _ => false,
        }
    }

    fn read(&self) -> Result<Vec<u8>, String> {
        match self {
            Self::Embedded(data) => monocode_core::composer::decode_image_data(data),
            Self::Path(path) => {
                use monocode_core::composer::MAX_EMBED_BYTES;
                use std::io::Read;
                let mut bytes = Vec::new();
                monocode_core::files::document::open_regular(path)?
                    .take(MAX_EMBED_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|error| error.to_string())?;
                if bytes.len() as u64 > MAX_EMBED_BYTES {
                    return Err("Image is larger than 20 MB.".into());
                }
                Ok(bytes)
            }
        }
    }
}

/// A chip covers 36px at up to 3x, so it keeps a sprite this tall, never the
/// full image. Opening the lightbox decodes the original separately.
const THUMBNAIL_SIDE: u32 = 108;
/// A Mono chat's sent photo fits a 240px square, kept at 2x.
pub(crate) const PHOTO_SIDE: f32 = 240.;
const PHOTO_PIXELS: u32 = 480;

/// Images are decoded off-thread when their chip is first built. Releasing the
/// entity frees the GPU sprite too; GPUI keeps atlas entries until told.
pub(crate) struct Photo {
    origin: Origin,
    bytes: usize,
    mime: SharedString,
    source: Option<ImageSource>,
    /// Shown whole at its own shape, like a photo in a messaging app, rather
    /// than cropped into a square chip.
    whole: bool,
    /// The decoded sprite's pixel size, which gives a whole photo its shape.
    shape: Option<(u32, u32)>,
}

impl Photo {
    pub(crate) fn new(origin: Origin, mime: SharedString, cx: &mut Context<Self>) -> Self {
        Self::build(origin, mime, false, cx)
    }

    pub(crate) fn whole(origin: Origin, mime: SharedString, cx: &mut Context<Self>) -> Self {
        Self::build(origin, mime, true, cx)
    }

    fn build(origin: Origin, mime: SharedString, whole: bool, cx: &mut Context<Self>) -> Self {
        let format = match mime.as_ref() {
            "image/jpeg" | "image/jpg" => gpui::ImageFormat::Jpeg,
            "image/gif" => gpui::ImageFormat::Gif,
            "image/webp" => gpui::ImageFormat::Webp,
            "image/svg+xml" => gpui::ImageFormat::Svg,
            "image/bmp" => gpui::ImageFormat::Bmp,
            "image/tiff" => gpui::ImageFormat::Tiff,
            _ => gpui::ImageFormat::Png,
        };
        let read = origin.clone();
        let work = cx.background_executor().spawn(async move {
            let bytes = read.read()?;
            let decoded = if whole {
                monocode_core::composer::fit_bgra(&bytes, PHOTO_PIXELS)
            } else {
                monocode_core::composer::thumbnail_bgra(&bytes, THUMBNAIL_SIDE)
            };
            Ok::<_, String>(match decoded {
                Ok(pixels) => Ok((
                    pixels.dimensions(),
                    Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])),
                )),
                // SVG and formats the decoder lacks still go through GPUI.
                Err(_) => Err(Arc::new(gpui::Image::from_bytes(format, bytes))),
            })
        });
        cx.spawn(async move |this, cx| {
            let (shape, source) = match work.await {
                Ok(Ok((shape, sprite))) => (Some(shape), Some(ImageSource::Render(sprite))),
                Ok(Err(encoded)) => (None, Some(ImageSource::from(encoded))),
                Err(_) => (None, None),
            };
            let _ = this.update(cx, |this, cx| {
                this.shape = shape;
                this.source = source;
                cx.notify();
            });
        })
        .detach();
        cx.on_release(|this, cx| {
            if let Some(source) = this.source.take() {
                source.evict(cx);
            }
        })
        .detach();
        Self {
            bytes: match &origin {
                Origin::Embedded(data) => {
                    monocode_core::remote::attachments::attachment_source_size(data)
                        .unwrap_or(data.len())
                }
                Origin::Path(_) => 0,
            },
            origin,
            mime,
            source: None,
            whole,
            shape: None,
        }
    }

    pub(crate) fn matches(&self, origin: &Origin, mime: &SharedString) -> bool {
        self.origin.same(origin) && &self.mime == mime
    }
}

/// A whole photo's size: its own shape inside the photo square. Formats
/// decoded by GPUI, such as SVG, fill the square.
fn photo_size(shape: Option<(u32, u32)>) -> (f32, f32) {
    match shape {
        Some((w, h)) if w > 0 && h > 0 => {
            let scale = PHOTO_SIDE / w.max(h) as f32;
            ((w as f32 * scale).round(), (h as f32 * scale).round())
        }
        _ => (PHOTO_SIDE, PHOTO_SIDE),
    }
}

impl Render for Photo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.whole {
            // AttachmentChip's `photo`: max-h-60 max-w-60 rounded-2xl.
            let (width, height) = photo_size(self.shape);
            let frame = div()
                .w(px(width))
                .h(px(height))
                .flex_shrink_0()
                .rounded(px(16.))
                .overflow_hidden();
            return match &self.source {
                Some(source) => frame
                    .child(
                        gpui::img(source.clone())
                            .size_full()
                            .rounded(px(16.))
                            .object_fit(gpui::ObjectFit::Cover),
                    )
                    .into_any_element(),
                // Until it decodes, a quiet square holds the photo's place.
                None => frame.bg(content(0.06)).into_any_element(),
            };
        }
        if let Some(source) = &self.source {
            attachment_thumbnail(source.clone())
        } else {
            div()
                .size(px(36.))
                .flex_shrink_0()
                .rounded_lg()
                .bg(content(0.04))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("file", 14.))
                .into_any_element()
        }
    }
}

fn file_chip(name: &str, title: Option<&str>, preview: Option<AnyElement>) -> gpui::Div {
    let label = |text: &str| {
        div()
            .min_w_0()
            .truncate()
            .text_size(px(11.))
            .line_height(px(15.))
            .child(text.to_owned())
    };
    div()
        .min_w_0()
        .max_w_full()
        .flex()
        .items_center()
        .gap_1p5()
        .px_1()
        .py_1()
        .rounded_md()
        .bg(content(0.06))
        .child(preview.unwrap_or_else(|| {
            crate::file_icons::file_type_icon(name, false, false, 16.).into_any_element()
        }))
        .child(
            div()
                .min_w_0()
                .max_w(px(140.))
                .flex()
                .flex_col()
                .children(title.map(label))
                .child(label(name).when(title.is_some(), |d| d.text_color(content(0.6)))),
        )
}

fn check_file(path: String, open: bool, window: &mut Window, cx: &mut Context<Option<bool>>) {
    let check = cx
        .background_executor()
        .spawn(async move { std::path::Path::new(&path).is_file().then_some(path) });
    cx.spawn_in(window, async move |state, cx| {
        let result = check.await;
        let _ = state.update_in(cx, |ready, window, cx| {
            *ready = Some(result.is_some());
            cx.notify();
            if open && let Some(path) = result {
                // OpenPath parses line numbers and percent escapes in links.
                let literal = path
                    .replace('%', "%25")
                    .replace('#', "%23")
                    .replace(':', "%3A");
                window.dispatch_action(Box::new(crate::file_editor::OpenPath(literal)), cx);
            }
        });
    })
    .detach();
}

impl TranscriptView {
    pub(super) fn agent_file(
        &mut self,
        file: Arc<monocode_core::toolbox::SentFile>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = SharedString::from(format!("agent-file-{at}-{}", file.path));
        let available = window.use_keyed_state(key.clone(), cx, |window, cx| {
            check_file(file.path.clone(), false, window, cx);
            None
        });
        let ready = *available.read(cx);
        let title = file.title.as_deref().filter(|s| !s.trim().is_empty());
        let name = file.name();
        let preview =
            monocode_core::composer::image_mime(std::path::Path::new(&file.path)).map(|mime| {
                if ready == Some(true) {
                    let image = Attachment {
                        path: Some(file.path.clone().into()),
                        name: name.to_owned().into(),
                        mime: mime.into(),
                        image: true,
                        data: None,
                    };
                    self.attachment_preview(&image, &format!("agent-{at}"), 0, false, cx)
                } else {
                    div().size(px(36.)).into_any_element()
                }
            });
        let chip = file_chip(name, title, preview)
            .id(key)
            .debug_selector(move || format!("agent-file-{at}"))
            .when(ready == Some(true), |chip| {
                let file = file.clone();
                chip.role(Role::Button)
                    .aria_label(format!("Open {name}"))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .hover(|s| s.bg(content(0.1)))
                    .focus_visible(|s| s.border_1().border_color(accent_color()))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        available
                            .update(cx, |_, cx| check_file(file.path.clone(), true, window, cx));
                    })
            });
        div()
            .min_w_0()
            .max_w_full()
            .flex()
            .flex_col()
            .items_start()
            .child(chip)
            .when(ready == Some(false), |d| {
                d.child(
                    div()
                        .debug_selector(move || format!("agent-file-missing-{at}"))
                        .text_size(px(11.))
                        .text_color(content(0.7))
                        .child("This file was moved or deleted"),
                )
            })
            .into_any_element()
    }

    pub(super) fn attachment_row(
        &mut self,
        files: &[Attachment],
        key: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_wrap()
            .gap_1p5()
            .children(files.iter().enumerate().map(|(ix, file)| {
                if file.image {
                    self.image_tile(file, key, ix, false, cx)
                        .size(px(36.))
                        .into_any_element()
                } else {
                    file_chip(&file.name, None, None).into_any_element()
                }
            }))
            .into_any_element()
    }

    /// A Mono chat's sent images, shown whole above the bubble like photos
    /// in a messaging app.
    pub(super) fn photo_row(
        &mut self,
        files: &[Attachment],
        key: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .max_w_full()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_1p5()
            .children(files.iter().enumerate().map(|(ix, file)| {
                self.image_tile(file, &format!("photo-{key}"), ix, true, cx)
                    .rounded(px(16.))
                    .into_any_element()
            }))
            .into_any_element()
    }

    fn attachment_preview(
        &mut self,
        file: &Attachment,
        key: &str,
        ix: usize,
        whole: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(origin) = Origin::of(file) {
            let key = format!("{key}-{ix}");
            let cached = self
                .attachment_images
                .get(&key)
                .filter(|photo| photo.read(cx).matches(&origin, &file.mime))
                .cloned();
            let photo = cached.unwrap_or_else(|| {
                let mime = file.mime.clone();
                let photo = cx.new(|cx| {
                    if whole {
                        Photo::whole(origin, mime, cx)
                    } else {
                        Photo::new(origin, mime, cx)
                    }
                });
                self.attachment_images.insert(key.clone(), photo.clone());
                // Bound decoded image ownership while scrolling long histories.
                while self.attachment_images.len() > 32
                    || self
                        .attachment_images
                        .values()
                        .map(|photo| photo.read(cx).bytes)
                        .sum::<usize>()
                        > 64 * 1024 * 1024
                {
                    let Some(old) = self
                        .attachment_images
                        .keys()
                        .find(|old| **old != key)
                        .cloned()
                    else {
                        break;
                    };
                    self.attachment_images.remove(&old);
                }
                photo
            });
            photo.into_any_element()
        } else {
            icon("file", 16.).into_any_element()
        }
    }

    /// An image that opens full screen. Its decoded sprite is cached by `key`
    /// and position, within a bound on how many and how large.
    fn image_tile(
        &mut self,
        file: &Attachment,
        key: &str,
        ix: usize,
        whole: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let photo = self.attachment_preview(file, key, ix, whole, cx);
        let source = file
            .data
            .as_ref()
            .map(|data| crate::image_lightbox::Source::Embedded {
                data: data.clone(),
                mime: file.mime.clone(),
            })
            .or_else(|| file.path.clone().map(crate::image_lightbox::Source::Path));
        let alt = file.name.clone();
        div()
            .id(SharedString::from(format!("attachment-{key}-{ix}")))
            .flex_shrink_0()
            .role(Role::Button)
            .focusable()
            .debug_selector(move || format!("transcript-image-{ix}"))
            .aria_label(format!("Open {} full screen", file.name))
            .when_some(source, |d, source| {
                d.cursor(gpui::CursorStyle::PointingHand)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        window.dispatch_action(
                            Box::new(crate::image_lightbox::Open {
                                source: source.clone(),
                                alt: alt.clone(),
                            }),
                            cx,
                        );
                    })
            })
            .child(photo)
    }
}

/// Splits a Mono chat message's files into the images shown whole above its
/// bubble and the files that stay inside it.
pub(super) fn split_photos(files: &[Attachment]) -> (Vec<Attachment>, Vec<Attachment>) {
    files
        .iter()
        .cloned()
        .partition(|file| file.image && Origin::of(file).is_some())
}

#[cfg(test)]
mod tests {
    #[test]
    fn photos_keep_their_shape_inside_the_photo_square() {
        assert_eq!(super::photo_size(Some((1920, 1080))), (240., 135.));
        assert_eq!(super::photo_size(Some((300, 900))), (80., 240.));
        assert_eq!(super::photo_size(None), (240., 240.));
    }

    #[test]
    fn only_images_with_pixels_leave_the_bubble() {
        let files = [
            serde_json::json!({"kind": "image", "name": "shot.png", "path": "/tmp/shot.png"}),
            serde_json::json!({"kind": "image", "name": "lost.png"}),
            serde_json::json!({"name": "notes.txt", "path": "/tmp/notes.txt"}),
        ]
        .map(super::Attachment::from_value);
        let (photos, rest) = super::split_photos(&files);
        let names = |files: &[super::Attachment]| {
            files.iter().map(|f| f.name.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(names(&photos), ["shot.png"]);
        assert_eq!(names(&rest), ["lost.png", "notes.txt"]);
    }

    use gpui::{
        Context, ImageSource, ImgResourceLoader, IntoElement, Render, Resource, Styled,
        TestAppContext, Window, img, px,
    };

    struct Viewer(ImageSource);

    impl Render for Viewer {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            img(self.0.clone()).size(px(2.))
        }
    }

    #[gpui::test]
    fn agent_file_fixture_previews_an_image_and_marks_a_missing_file(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = super::TranscriptView::new();
            let rows = crate::fixtures::chat()
                .rows
                .into_iter()
                .filter(|r| r.role == "agent-file")
                .collect();
            view.patch(0, rows, cx);
            view
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("agent-file-0").is_some());
        assert!(cx.debug_bounds("agent-file-1").is_some());
        assert!(cx.debug_bounds("agent-file-missing-2").is_some());
        view.update(cx, |view, cx| {
            assert!(
                view.attachment_images
                    .values()
                    .any(|photo| photo.read(cx).source.is_some())
            );
        });
    }

    #[gpui::test]
    fn evicting_a_decoded_source_frees_its_sprite(cx: &mut TestAppContext) {
        let path = std::env::temp_dir().join(format!("photo-evict-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let resource = Resource::Path(path.clone().into());
        let source = ImageSource::Resource(resource.clone());
        let (_view, cx) = cx.add_window_view(|_, _| Viewer(source.clone()));
        cx.run_until_parked();
        let image = cx
            .update(|_, cx| cx.fetch_asset::<ImgResourceLoader>(&resource))
            .and_then(Result::ok)
            .expect("the image should have decoded");
        assert!(cx.update(|window, _| window.has_image_atlas_entry(&image)));

        // Views release their images from outside any window update.
        let app: &TestAppContext = cx;
        app.update(|cx| source.evict(cx));
        assert!(!cx.update(|window, _| window.has_image_atlas_entry(&image)));
        assert!(!cx.update(|_, cx| source.is_asset_cached(cx)));
        let _ = std::fs::remove_file(path);
    }
}

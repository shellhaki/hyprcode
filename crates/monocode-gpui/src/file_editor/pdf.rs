//! Static PDF pages. Only the current request can publish a picture.
use super::*;

unsafe extern "C" {
    fn hypr_pdf_page(
        bytes: *const u8,
        length: usize,
        index: usize,
        pixels: *mut u8,
        capacity: usize,
        width: *mut usize,
        height: *mut usize,
    ) -> i32;
}

struct Page {
    image: Arc<RenderImage>,
    aspect: f32,
    count: usize,
}

fn draw(bytes: &[u8], index: usize) -> Result<Page, &'static str> {
    let mut pixels = vec![255; 2048 * 3072 * 4];
    let (mut width, mut height) = (0, 0);
    // The synchronous bridge checks capacity and retains neither pointer.
    let count = unsafe {
        hypr_pdf_page(
            bytes.as_ptr(),
            bytes.len(),
            index,
            pixels.as_mut_ptr(),
            pixels.len(),
            &mut width,
            &mut height,
        )
    };
    match count {
        -2 => return Err("This PDF is locked. Open an unlocked copy."),
        -3 => {
            return Err(
                "This PDF uses features that cannot be previewed safely. Open it in another app.",
            );
        }
        ..=0 => return Err("Cannot read this PDF. Check that the file is complete."),
        _ => {}
    }
    pixels.truncate(width * height * 4);
    let buffer = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
        .ok_or("Cannot draw this page.")?;
    Ok(Page {
        image: Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
        aspect: width as f32 / height as f32,
        count: count as usize,
    })
}

pub(super) struct Preview {
    pub(super) version: document::PdfVersion,
    bytes: Arc<Vec<u8>>,
    index: usize,
    count: usize,
    zoom: u32,
    page: Option<Page>,
    error: Option<&'static str>,
    task: Option<Task<()>>,
    request: u64,
    scroll: gpui::ScrollHandle,
}

#[derive(Clone, Copy)]
enum Action {
    Previous,
    Next,
    Smaller,
    Larger,
    Fit,
    Cancel,
    Retry,
}

impl Preview {
    pub(super) fn new(
        bytes: Vec<u8>,
        version: document::PdfVersion,
        visible: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut preview = Self {
            bytes: Arc::new(bytes),
            version,
            index: 0,
            count: 0,
            zoom: 100,
            page: None,
            error: None,
            task: None,
            request: 0,
            scroll: Default::default(),
        };
        cx.on_release(|this, cx| this.clear(cx)).detach();
        preview.set_visible(visible, cx);
        preview
    }

    fn clear(&mut self, cx: &mut App) {
        self.request += 1;
        self.task = None;
        if let Some(page) = self.page.take() {
            cx.defer(move |cx| cx.drop_image(page.image, None));
        }
    }

    pub(super) fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if !visible {
            self.clear(cx);
        } else if self.page.is_none() && self.task.is_none() && self.error.is_none() {
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.error = None;
        self.scroll.set_offset(Default::default());
        let request = self.request;
        let index = self.index;
        let bytes = self.bytes.clone();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { draw(&bytes, index) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.finish(request, result);
                cx.notify();
            });
        }));
    }

    fn finish(&mut self, request: u64, result: Result<Page, &'static str>) {
        if request != self.request {
            return;
        }
        self.task = None;
        match result {
            Ok(page) => {
                self.count = page.count;
                self.page = Some(page);
            }
            Err(message) => self.error = Some(message),
        }
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        use Action::*;
        match action {
            Previous if self.index > 0 => {
                self.index -= 1;
                self.load(cx);
            }
            Next if self.index + 1 < self.count => {
                self.index += 1;
                self.load(cx);
            }
            Smaller => self.zoom = (self.zoom - 25).max(50),
            Larger => self.zoom = (self.zoom + 25).min(400),
            Fit => {
                self.zoom = 100;
                self.scroll.set_offset(Default::default());
            }
            Cancel => {
                self.clear(cx);
                self.error = Some("Preview cancelled.");
            }
            Retry => self.load(cx),
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn key(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let action = match (
            key.modifiers.platform || key.modifiers.control,
            key.key.as_str(),
        ) {
            (false, "left" | "pageup") => Action::Previous,
            (false, "right" | "pagedown") => Action::Next,
            (true, "=" | "+") => Action::Larger,
            (true, "-") => Action::Smaller,
            (true, "0") => Action::Fit,
            _ => return,
        };
        self.act(action, cx);
        cx.stop_propagation();
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use Action::*;
        let button = |label: &'static str, action, enabled| {
            div()
                .id(label)
                .debug_selector(move || label.into())
                .role(Role::Button)
                .aria_label(label)
                .rounded_md()
                .px_1p5()
                .py_1()
                .text_color(content(if enabled { 0.92 } else { 0.38 }))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(content(0.1)))
                        .on_click(cx.listener(move |this, _, _, cx| this.act(action, cx)))
                })
                .child(label)
        };
        let body = if let Some(page) = &self.page {
            div()
                .id("pdf-scroll")
                .flex_1()
                .min_h_0()
                .overflow_scroll()
                .track_scroll(&self.scroll)
                .child(
                    div()
                        .debug_selector(|| "pdf-page".into())
                        .w(gpui::relative(self.zoom as f32 / 100.))
                        .aspect_ratio(page.aspect)
                        .child(img(ImageSource::Render(page.image.clone())).size_full()),
                )
                .into_any_element()
        } else {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .p_3()
                .child(self.error.unwrap_or("Drawing page…"))
                .child(if self.error.is_some() {
                    button("Retry", Retry, true)
                } else {
                    button("Cancel", Cancel, true)
                })
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.))
            .text_color(content(0.8))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .flex_shrink_0()
                    .child("View only")
                    .child(button("Previous", Previous, self.index > 0))
                    .when(self.count > 0, |d| {
                        d.child(format!("{} / {}", self.index + 1, self.count))
                    })
                    .child(button("Next", Next, self.index + 1 < self.count))
                    .child(button("−", Smaller, self.zoom > 50))
                    .child(format!("{}%", self.zoom))
                    .child(button("+", Larger, self.zoom < 400))
                    .child(button("Fit width", Fit, true)),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use std::fmt::Write;

    fn sample(words: &[&str], catalog: &str, trailer: &str) -> Vec<u8> {
        let kids = (0..words.len())
            .map(|i| format!("{} 0 R ", 4 + 2 * i))
            .collect::<String>();
        let mut objects = vec![
            format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>"),
            format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", words.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        ];
        for (i, word) in words.iter().enumerate() {
            let scale = if i == 2 { 50 } else { 1 };
            let stream = format!(
                "BT /F1 {} Tf {} {} Td ({word}) Tj ET",
                80 * scale,
                30 * scale,
                200 * scale
            );
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", 400*scale, 500*scale, 5+2*i));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{stream}\nendstream",
                stream.len()
            ));
        }
        let mut pdf = String::from("%PDF-1.5\n");
        let size = objects.len() + 1;
        let mut xref = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for (i, object) in objects.iter().enumerate() {
            writeln!(xref, "{:010} 00000 n ", pdf.len()).unwrap();
            writeln!(pdf, "{} 0 obj\n{object}\nendobj", i + 1).unwrap();
        }
        let start = pdf.len();
        writeln!(
            pdf,
            "{xref}trailer\n<< /Size {size} /Root 1 0 R {trailer} >>\nstartxref\n{start}\n%%EOF"
        )
        .unwrap();
        pdf.into_bytes()
    }

    #[test]
    fn refuses_locked_and_external_documents_and_ignores_actions() {
        let lock = "/ID[<C3A435C2A5592F2F2C7FC28138C2B2C2><9A1503FD50168C6EA122654DB196BD9F>]
            /Encrypt<</Filter/Standard/R 4/V 4/Length 128/P -4/EncryptMetadata true/StmF/StdCF/StrF/StdCF
            /CF<</StdCF<</AuthEvent/DocOpen/CFM/AESV2/Length 16>>>>
            /O<12BF8546C5226569E765906CAF64E4429A4C20D6E996FDEF963E9B5080F9E083>
            /U<B79BB9767F75036B6761B50FFF4975BC28BF4E5E4E758A4164004E56FFFA0108>>>";
        assert!(
            draw(&sample(&["LOCK"], "", lock), 0)
                .err()
                .unwrap()
                .contains("locked")
        );
        for entry in [
            "/Open#41ction << /S /JavaScript /JS (1) >>",
            "/AcroForm <<>>",
            "/Names << /EmbeddedFiles <<>> >>",
            "/AA << /WC << /S /URI /URI (https://example.invalid) >> >>",
        ] {
            let page = draw(&sample(&["LINK"], entry, ""), 0).unwrap();
            assert_eq!(letters(&page), 4);
        }
        let mut outside = String::from_utf8(sample(&["NO"], "", "")).unwrap();
        outside = outside.replacen("<< /Length", "<< /Ref 1 0 R /Length", 1);
        assert!(
            draw(outside.as_bytes(), 0)
                .err()
                .unwrap()
                .contains("safely")
        );
    }

    fn open(words: &[&str], cx: &mut TestAppContext) -> (PathBuf, gpui::WindowHandle<FileEditor>) {
        let path = std::env::temp_dir().join(format!(
            "hypr-pdf-{}-{}.PDF",
            std::process::id(),
            words.len()
        ));
        std::fs::write(&path, sample(words, "", "")).unwrap();
        let window = cx.update(|cx| {
            cx.set_global(crate::settings::Preferences {
                autosave: true,
                ..Default::default()
            });
            bind(cx);
            cx.open_window(Default::default(), |w, cx| {
                let git = cx.new(|cx| {
                    ProjectGit::new(std::env::temp_dir().to_string_lossy().into_owned(), cx)
                });
                let view = cx.new(|cx| {
                    FileEditor::new_deferred(path.to_string_lossy().into_owned(), git, cx)
                });
                view.update(cx, |e, cx| {
                    e.set_visible(true, cx);
                    w.focus(&e.focus, cx);
                });
                view
            })
            .unwrap()
        });
        cx.run_until_parked();
        (path, window)
    }

    fn letters(page: &Page) -> usize {
        let mut ink = [false; 2048];
        for row in page
            .image
            .as_bytes(0)
            .unwrap()
            .as_chunks::<{ 2048 * 4 }>()
            .0
        {
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                ink[x] |= pixel[0] < 128;
            }
        }
        ink.windows(2).filter(|p| !p[0] && p[1]).count()
    }

    #[gpui::test]
    fn word_is_visible_and_save_and_autosave_leave_bytes_alone(cx: &mut TestAppContext) {
        let (path, window) = open(&["HELLO"], cx);
        let visual = &mut VisualTestContext::from_window(window.into(), cx);
        assert!(visual.debug_bounds("pdf-page").unwrap().size.height > px(100.));
        visual.simulate_keystrokes("a cmd-s");
        window
            .update(cx, |e, _, cx| {
                e.save(cx);
                e.schedule_autosave(cx);
                assert!(e.document.is_none() && !e.dirty && !e.saving && e.autosave.is_none());
                let pdf = e.pdf.as_ref().unwrap().read(cx);
                assert_eq!(pdf.count, 1);
                assert_eq!(letters(pdf.page.as_ref().unwrap()), 5);
            })
            .unwrap();
        cx.executor().advance_clock(Duration::from_millis(1500));
        cx.run_until_parked();
        assert_eq!(std::fs::read(&path).unwrap(), sample(&["HELLO"], "", ""));
        std::fs::write(&path, b"renamed text").unwrap();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        window
            .update(cx, |e, _, cx| {
                assert!(e.disk_changed);
                e.load(true, cx);
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |e, _, _| {
                assert!(e.pdf.is_none() && e.document.is_none());
                assert!(e.unsupported.as_ref().unwrap().contains("not a PDF"));
            })
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"renamed text");
        std::fs::remove_file(path).unwrap();
    }

    #[gpui::test]
    fn navigation_zoom_and_late_first_page(cx: &mut TestAppContext) {
        let (path, window) = open(&["I", "II", "III"], cx);
        let visual = &mut VisualTestContext::from_window(window.into(), cx);
        let pdf = window.update(cx, |e, _, _| e.pdf.clone().unwrap()).unwrap();
        let fit = visual.debug_bounds("pdf-page").unwrap().size.width;
        let first = pdf.update(cx, |p, cx| {
            assert_eq!(p.count, 3);
            p.act(Action::Previous, cx);
            assert_eq!(p.index, 0);
            let first = (p.request, p.page.take().unwrap());
            p.act(Action::Next, cx);
            first
        });
        visual.run_until_parked();
        assert_eq!(
            pdf.read_with(cx, |p, _| letters(p.page.as_ref().unwrap())),
            2
        );
        for button in ["Next", "Next", "+"] {
            let bounds = visual.debug_bounds(button).unwrap();
            visual.simulate_click(bounds.center(), Default::default());
            visual.run_until_parked();
        }
        assert!(visual.debug_bounds("pdf-page").unwrap().size.width > fit);
        pdf.update(cx, |p, cx| {
            p.finish(first.0, Ok(first.1));
            assert_eq!((p.index, p.zoom), (2, 125));
            let page = p.page.as_ref().unwrap();
            assert_eq!(letters(page), 3);
            assert!(page.image.as_bytes(0).unwrap().len() <= 2048 * 3072 * 4);
            p.act(Action::Fit, cx);
            p.act(Action::Previous, cx);
            p.set_visible(false, cx);
        });
        cx.run_until_parked();
        pdf.update(cx, |p, cx| {
            assert!(p.page.is_none() && p.task.is_none());
            p.set_visible(true, cx);
        });
        cx.run_until_parked();
        assert_eq!(visual.debug_bounds("pdf-page").unwrap().size.width, fit);
        assert_eq!(
            pdf.read_with(cx, |p, _| letters(p.page.as_ref().unwrap())),
            2
        );
        std::fs::remove_file(path).unwrap();
    }
}

//! A person-controlled, temporary WebKit view for the Explorer pane.
use super::{RightPanel, pane_header};
use crate::input::{Input, Submitted};
use crate::theme::{accent_color, content};
use gpui::{Context, Entity, Focusable, Role, Window, canvas, div, prelude::*, px};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject,
};
use objc2_app_kit::NSView;
use objc2_foundation::{
    NSError, NSHTTPURLResponse, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSURL, NSURLRequest,
};
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationResponse, WKNavigationResponsePolicy, WKWebView, WKWebViewConfiguration,
    WKWebsiteDataStore,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::net::IpAddr;

const INVALID: &str = "Enter a valid web address or local port.";
const DOWNLOAD: &str = "Downloads are blocked in this pane.";
const INSECURE: &str = "Use HTTPS for sites outside this Mac.";

fn local(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn port(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u16>().is_ok_and(|p| p > 0)
}

fn address(text: &str) -> Option<String> {
    if port(text) {
        return Some(format!("http://localhost:{text}"));
    }
    if text
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let (scheme, rest) = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => ("https", rest),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => ("http", rest),
        _ => ("", text),
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = match authority.rsplit_once(':') {
        Some((host, number)) if !authority.ends_with(']') => {
            if !port(number) {
                return None;
            }
            host
        }
        _ => authority,
    };
    if !valid_host(host) {
        return None;
    }
    let scheme = match scheme {
        "" if local(host) => "http",
        "" => "https",
        other => other,
    };
    Some(format!("{scheme}://{rest}"))
}

fn valid_host(host: &str) -> bool {
    if let Some(ip) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return host.parse::<std::net::Ipv4Addr>().is_ok();
    }
    host.eq_ignore_ascii_case("localhost")
        || (host.contains('.')
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label.chars().all(|c| c.is_alphanumeric() || c == '-')
            }))
}

fn policy(url: &NSURL) -> Result<(), &'static str> {
    if url
        .absoluteString()
        .is_some_and(|s| s.to_string() == "about:blank")
    {
        return Ok(());
    }
    let host = url.host().ok_or(INVALID)?.to_string();
    if host.is_empty() || url.user().is_some() || url.password().is_some() {
        return Err(INVALID);
    }
    match url
        .scheme()
        .ok_or(INVALID)?
        .to_string()
        .to_ascii_lowercase()
        .as_str()
    {
        "https" => Ok(()),
        "http" if local(&host) => Ok(()),
        "http" => Err(INSECURE),
        _ => Err(INVALID),
    }
}

enum Event {
    Loading(String),
    Current(String),
    Blocked(&'static str),
    Failed(&'static str),
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "HyprBrowserNavigation"]
    #[thread_kind = MainThreadOnly]
    #[ivars = async_channel::Sender<Event>]
    struct Navigation;
    unsafe impl NSObjectProtocol for Navigation {}
    unsafe impl WKNavigationDelegate for Navigation {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        unsafe fn decide(
            &self, web: &WKWebView, action: &WKNavigationAction,
            reply: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let request = unsafe { action.request() };
            let frame = unsafe { action.targetFrame() };
            let url = request.URL();
            let result = if unsafe { action.shouldPerformDownload() } {
                Err(DOWNLOAD)
            } else {
                url.as_deref().ok_or(INVALID).and_then(policy)
            };
            if let Err(message) = result {
                let _ = self.ivars().try_send(Event::Blocked(message));
                reply.call((WKNavigationActionPolicy::Cancel,));
            } else if let Some(frame) = frame {
                if unsafe { frame.isMainFrame() }
                    && let Some(s) = url.and_then(|u| u.absoluteString()) {
                    let _ = self.ivars().try_send(Event::Loading(s.to_string()));
                }
                reply.call((WKNavigationActionPolicy::Allow,));
            } else {
                reply.call((WKNavigationActionPolicy::Cancel,));
                unsafe { web.loadRequest(&request) };
            }
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        unsafe fn response(
            &self, _: &WKWebView, navigation: &WKNavigationResponse,
            reply: &block2::DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            let response = unsafe { navigation.response() };
            let attachment = response.downcast_ref::<NSHTTPURLResponse>()
                .and_then(|r| r.valueForHTTPHeaderField(&NSString::from_str("Content-Disposition")))
                .is_some_and(|s| s.to_string().trim_start().to_ascii_lowercase().starts_with("attachment"));
            let result = if attachment || !unsafe { navigation.canShowMIMEType() } {
                Err(DOWNLOAD)
            } else {
                response.URL().as_deref().ok_or(INVALID).and_then(policy)
            };
            reply.call((match result {
                Ok(()) => WKNavigationResponsePolicy::Allow,
                Err(message) => {
                    let _ = self.ivars().try_send(Event::Blocked(message));
                    WKNavigationResponsePolicy::Cancel
                }
            },));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        unsafe fn committed(&self, web: &WKWebView, _: Option<&WKNavigation>) {
            self.current(web);
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        unsafe fn finished(&self, web: &WKWebView, _: Option<&WKNavigation>) {
            self.current(web);
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        unsafe fn provisional(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.failed(error);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        unsafe fn failure(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.failed(error);
        }
    }
);

impl Navigation {
    fn current(&self, web: &WKWebView) {
        if let Some(url) = unsafe { web.URL() }.and_then(|u| u.absoluteString()) {
            let _ = self.ivars().try_send(Event::Current(url.to_string()));
        }
    }

    fn failed(&self, error: &NSError) {
        let message = match error.code() {
            -999 | 102 => return, // Superseded navigation or a policy cancellation.
            -1206..=-1200 => "Could not verify the site's secure connection.",
            -1022 => INSECURE,
            -1001 => "The site took too long to respond.",
            _ => "Could not load this page. Check the address and your connection.",
        };
        let _ = self.ivars().try_send(Event::Failed(message));
    }
}

struct Page {
    _navigation: Retained<Navigation>,
    web: Retained<WKWebView>,
}

impl Page {
    fn new(mtm: MainThreadMarker, sender: async_channel::Sender<Event>) -> Self {
        unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
            let web = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                NSRect::default(),
                &config,
            );
            let navigation: Retained<Navigation> =
                msg_send![super(Navigation::alloc(mtm).set_ivars(sender)), init];
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*navigation)));
            Self {
                _navigation: navigation,
                web,
            }
        }
    }

    fn viewport(&self) -> impl IntoElement + use<> {
        let view = self.web.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let Ok(handle) = HasWindowHandle::window_handle(window) else {
                    return;
                };
                let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                    return;
                };
                // The AppKit content view lives through GPUI paint.
                let parent = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
                let zoom = window.content_zoom();
                let rect = bounds
                    .intersect(&window.content_mask().bounds)
                    .map(|v| v * zoom);
                if rect.size.width <= px(0.) || rect.size.height <= px(0.) {
                    view.setHidden(true);
                    return;
                }
                let y = if parent.isFlipped() {
                    f64::from(rect.top())
                } else {
                    parent.bounds().size.height - f64::from(rect.bottom())
                };
                view.setFrame(NSRect::new(
                    NSPoint::new(f64::from(rect.left()), y),
                    NSSize::new(f64::from(rect.size.width), f64::from(rect.size.height)),
                ));
                unsafe { view.setPageZoom(f64::from(zoom)) };
                if unsafe { view.superview() }.is_none() {
                    parent.addSubview(&view);
                }
                view.setHidden(false);
            },
        )
        .flex_1()
        .min_h_0()
        .w_full()
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        unsafe { self.web.stopLoading() };
        self.web.removeFromSuperview();
    }
}

pub(super) struct Browser {
    input: Entity<Input>,
    page: Option<Page>,
    project: Option<String>,
    covered: bool,
    target: String,
    message: Option<&'static str>,
    retry: bool,
}

impl Browser {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| Input::field("Address", "Address", content(0.6), cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.subscribe_in(&input, window, |this, input, _: &Submitted, window, cx| {
            let url = address(&input.read(cx).content);
            this.load(url, window, cx);
        })
        .detach();
        Self {
            input,
            page: None,
            project: None,
            covered: false,
            target: String::new(),
            message: None,
            retry: false,
        }
    }

    fn load(&mut self, url: Option<String>, window: &Window, cx: &mut Context<Self>) {
        cx.notify();
        self.retry = false;
        let Some(url) = url.and_then(|s| NSURL::URLWithString(&NSString::from_str(&s))) else {
            self.message = Some(INVALID);
            return;
        };
        if let Err(message) = policy(&url) {
            self.message = Some(message);
            return;
        }
        if self.page.is_none() {
            let Some(mtm) =
                MainThreadMarker::new().filter(|_| HasWindowHandle::window_handle(window).is_ok())
            else {
                self.message = Some("WebKit needs a Mac window.");
                return;
            };
            let (sender, events) = async_channel::unbounded();
            self.page = Some(Page::new(mtm, sender));
            // Deliver WebKit callbacks outside GPUI's current entity update.
            cx.spawn(async move |this, cx| {
                while let Ok(event) = events.recv().await {
                    if this.update(cx, |this, cx| this.event(event, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        if let Some(page) = &self.page {
            self.message = Some("Loading…");
            unsafe { page.web.loadRequest(&NSURLRequest::requestWithURL(&url)) };
        }
    }

    fn event(&mut self, event: Event, cx: &mut Context<Self>) {
        self.retry = matches!(event, Event::Failed(_));
        self.message = match event {
            Event::Loading(url) => {
                self.target = url;
                Some("Loading…")
            }
            Event::Current(url) => {
                if self.input.read(cx).content.as_ref() != url {
                    self.input.update(cx, |i, cx| i.set_text(url, cx));
                }
                None
            }
            Event::Failed(message) => {
                if let Some(page) = &self.page {
                    page.web.setHidden(true);
                }
                self.input
                    .update(cx, |i, cx| i.set_text(self.target.clone(), cx));
                Some(message)
            }
            Event::Blocked(message) => Some(message),
        };
        cx.notify();
    }
}

fn button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .focus_visible(|s| s.border_1().border_color(accent_color()))
        .cursor_pointer()
        .rounded(px(4.))
        .px_2()
        .py_1()
        .hover(|s| s.bg(content(0.1)))
        .child(label)
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let controls = div()
            .id("browser-controls")
            .debug_selector(|| "browser-controls".into())
            .flex()
            .flex_wrap()
            .items_center()
            .child(
                button("browser-back", "Back").on_click(cx.listener(|this, _, _, _| {
                    if let Some(page) = &this.page {
                        unsafe { page.web.goBack() };
                    }
                })),
            )
            .child(
                button("browser-forward", "Forward").on_click(cx.listener(|this, _, _, _| {
                    if let Some(page) = &this.page {
                        unsafe { page.web.goForward() };
                    }
                })),
            )
            .child(
                button("browser-reload", "Reload").on_click(cx.listener(|this, _, _, _| {
                    if let Some(page) = &this.page {
                        unsafe { page.web.reload() };
                    }
                })),
            )
            .child(
                button("browser-external", "Open in browser").on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(url) = this.page.as_ref().and_then(|p| unsafe { p.web.URL() })
                            && policy(&url).is_ok()
                            && let Some(s) = url.absoluteString()
                            && s.to_string() != "about:blank"
                        {
                            cx.open_url(&s.to_string());
                        }
                    },
                )),
            );
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .text_size(px(12.))
            .text_color(content(0.85))
            .child(
                div()
                    .mx_2()
                    .py_1()
                    .px_2()
                    .rounded_md()
                    .bg(content(0.07))
                    .child(self.input.clone()),
            )
            .child(controls)
            .children(
                self.message
                    .or_else(|| {
                        self.page
                            .is_none()
                            .then_some("Type an address, for example localhost:3000")
                    })
                    .map(|message| div().px_2().child(message)),
            )
            .when(self.retry, |view| {
                view.child(button("browser-retry", "Retry").on_click(cx.listener(
                    |this, _, window, cx| this.load(Some(this.target.clone()), window, cx),
                )))
            })
            .when(!self.covered && !self.retry, |view| {
                view.child(
                    div()
                        .id("browser-viewport")
                        .debug_selector(|| "browser-viewport".into())
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .children(self.page.as_ref().map(Page::viewport)),
                )
            })
    }
}

impl RightPanel {
    pub(crate) fn browser_open(&self) -> bool {
        self.browser.is_some()
    }

    pub(crate) fn hide_browser(&self, cx: &gpui::App) {
        if let Some(page) = self.browser.as_ref().and_then(|b| b.read(cx).page.as_ref()) {
            page.web.setHidden(true);
        }
    }

    pub(crate) fn sync_browser(&mut self, project: &str, covered: bool, cx: &mut Context<Self>) {
        let Some(browser) = &self.browser else { return };
        if browser
            .read(cx)
            .project
            .as_deref()
            .is_some_and(|p| p != project)
        {
            self.browser = None;
            self.sync_panes(cx);
            cx.notify();
            return;
        }
        browser.update(cx, |browser, cx| {
            browser.project.get_or_insert_with(|| project.to_owned());
            if browser.covered != covered {
                browser.covered = covered;
                if covered && let Some(page) = &browser.page {
                    page.web.setHidden(true);
                }
                cx.notify();
            }
        });
    }

    pub(super) fn browser_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = if self.browser.is_some() {
            "Close Browser"
        } else {
            "Open Browser"
        };
        pane_header("browser-bar", "Browser").child(button("browser-toggle", label).on_click(
            cx.listener(|this, _, window, cx| {
                if this.browser.take().is_none() {
                    this.browser = Some(cx.new(|cx| Browser::new(window, cx)));
                }
                this.sync_panes(cx);
                cx.notify();
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{git_status::ProjectGit, right_panel::RightTab};
    use gpui::{TestAppContext, VisualTestContext};

    #[test]
    fn addresses_never_search_or_accept_credentials() {
        for (typed, expected) in [
            ("3000", "http://localhost:3000"),
            ("localhost:3000", "http://localhost:3000"),
            ("127.0.0.1:5173", "http://127.0.0.1:5173"),
            ("[::1]:8000/path", "http://[::1]:8000/path"),
            ("example.com", "https://example.com"),
            (
                "example.com:8080/a?q=b#c",
                "https://example.com:8080/a?q=b#c",
            ),
            ("https://localhost:3000", "https://localhost:3000"),
            ("localhost.example.com", "https://localhost.example.com"),
        ] {
            assert_eq!(address(typed).as_deref(), Some(expected));
            assert_eq!(
                policy(&NSURL::URLWithString(&NSString::from_str(expected)).unwrap()),
                Ok(())
            );
        }
        for bad in [
            "",
            "0",
            "65536",
            "word",
            "two words",
            "example.com/a b",
            "user@host",
            "https://user:pass@example.com",
            "javascript:alert(1)",
            "file:///tmp/a",
            "data:text/html,test",
            "localhost:99999",
            "https://",
            "example..com",
            "127.0.0.999",
            "[::1]:oops",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn navigation_rejects_other_schemes_and_insecure_remote_pages() {
        for blocked in [
            "file:///tmp/a",
            "javascript:alert(1)",
            "data:text/html,test",
            "about:config",
            "mailto:user@example.com",
            "custom://example.com",
            "http://localhost.example.com",
            "http://example.com",
            "https://user@example.com",
        ] {
            let url = NSURL::URLWithString(&NSString::from_str(blocked)).unwrap();
            assert!(policy(&url).is_err(), "{blocked}");
        }
        assert!(policy(&NSURL::URLWithString(&NSString::from_str("about:blank")).unwrap()).is_ok());
    }
    #[gpui::test]
    fn browser_opens_and_closes_without_changing_project_tabs(cx: &mut TestAppContext) {
        let window = cx.update(|cx| {
            crate::input::bind(cx);
            cx.open_window(Default::default(), |window, cx| {
                let git = cx.new(|cx| ProjectGit::new(String::new(), cx));
                cx.new(|cx| RightPanel::new(git, RightTab::Files, vec![], window, cx))
            })
            .unwrap()
        });
        let visual = &mut VisualTestContext::from_window(window.into(), cx);
        let tabs = window
            .update(visual, |panel, _, cx| {
                panel.set_shown(true, cx);
                panel.tabs()
            })
            .unwrap();
        for open in [true, false, true] {
            visual.run_until_parked();
            let toggle = visual.debug_bounds("browser-toggle").unwrap();
            visual.simulate_click(toggle.center(), Default::default());
            visual.run_until_parked();
            assert_eq!(visual.debug_bounds("browser-controls").is_some(), open);
            window
                .update(visual, |panel, _, _| {
                    assert_eq!(panel.tabs(), tabs);
                    assert_eq!(panel.tab(), RightTab::Files);
                })
                .unwrap();
        }
        visual.simulate_input("invalid");
        visual.simulate_keystrokes("enter");
        visual.run_until_parked();
        window
            .update(visual, |panel, _, cx| {
                let browser = panel.browser.as_ref().unwrap().read(cx);
                assert_eq!(browser.message, Some(INVALID));
                assert!(browser.page.is_none());
                panel.browser.as_ref().unwrap().update(cx, |browser, cx| {
                    browser.event(Event::Loading("https://example.com".into()), cx);
                    browser.event(Event::Failed("Unavailable"), cx);
                    assert!(browser.retry);
                    browser.event(Event::Current("https://example.com/next".into()), cx);
                    assert_eq!(
                        browser.input.read(cx).content.as_ref(),
                        "https://example.com/next"
                    );
                    assert!(!browser.retry);
                });
                panel.select(RightTab::Graph, cx);
                assert!(panel.browser.is_none());
            })
            .unwrap();
        visual.run_until_parked();
        assert!(visual.debug_bounds("browser-controls").is_none());
    }
}

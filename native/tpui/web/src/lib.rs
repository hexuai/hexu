//! WebAssembly (`wasm32-unknown-unknown`) browser target for TurboPaseo (TPUI).
//!
//! Renders an `egui` workspace UI onto an HTML `<canvas>` using `eframe`, preferring a
//! low-overhead opaque WebGL2 context by default with `?renderer=webgpu|webgl2` overrides,
//! and connecting over same-origin WebSocket (or in-page `?demo`) to a Paseo daemon.

pub mod app;
pub mod demo;
pub mod fonts;
pub mod icons;
pub mod markdown;
pub mod protocol;
pub mod session;
pub mod theme;
pub mod transport;
pub mod url_util;

/// Active browser graphics backend reported in the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphicsBackend {
    WebGpu {
        adapter: Option<String>,
    },
    WebGl2 {
        renderer: Option<String>,
        fallback_reason: Option<String>,
    },
}

impl GraphicsBackend {
    pub const fn short_label(&self) -> &'static str {
        match self {
            Self::WebGpu { .. } => "WebGPU",
            Self::WebGl2 { .. } => "WebGL2",
        }
    }

    pub fn detail_text(&self) -> String {
        match self {
            Self::WebGpu { adapter } => match adapter.as_deref().filter(|s| !s.is_empty()) {
                Some(name) => format!("Active backend: WebGPU ({name})"),
                None => "Active backend: WebGPU".to_owned(),
            },
            Self::WebGl2 {
                renderer,
                fallback_reason,
            } => {
                let mut text = match renderer.as_deref().filter(|s| !s.is_empty()) {
                    Some(name) => format!("Active backend: WebGL2 ({name})"),
                    None => "Active backend: WebGL2".to_owned(),
                };
                if let Some(reason) = fallback_reason.as_deref().filter(|s| !s.is_empty()) {
                    text.push_str("\nFallback: ");
                    text.push_str(reason);
                }
                text
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web_boot {
    use crate::GraphicsBackend;
    use crate::app::TpuiWebApp;
    use crate::theme::ThemeMode;
    use crate::url_util::{
        RendererPreference, derive_same_origin_ws_url, resolve_initial_theme,
        resolve_initial_ws_url, resolve_renderer_preference, wants_demo,
    };
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;
    use web_sys::{Document, HtmlCanvasElement, WebGl2RenderingContext, WebglDebugRendererInfo};

    fn browser_has_webgpu(window: &web_sys::Window) -> bool {
        let nav = window.navigator();
        js_sys::Reflect::get(&nav, &JsValue::from_str("gpu"))
            .ok()
            .is_some_and(|val| !val.is_undefined() && !val.is_null())
    }

    fn get_canvas(document: &Document, canvas_id: &str) -> Result<HtmlCanvasElement, JsValue> {
        document
            .get_element_by_id(canvas_id)
            .ok_or_else(|| JsValue::from_str(&format!("Canvas element #{canvas_id} not found")))?
            .dyn_into::<HtmlCanvasElement>()
            .map_err(|_| JsValue::from_str(&format!("Element #{canvas_id} is not a <canvas>")))
    }

    /// Replaces the `<canvas>` node with a clean clone before switching backends so a previously
    /// attempted rendering context does not block a different context type.
    fn recreate_canvas(document: &Document, canvas_id: &str) -> Result<HtmlCanvasElement, JsValue> {
        let old = get_canvas(document, canvas_id)?;
        let fresh: HtmlCanvasElement = document.create_element("canvas")?.dyn_into()?;
        fresh.set_id(canvas_id);
        if let Some(label) = old.get_attribute("aria-label") {
            let _ = fresh.set_attribute("aria-label", &label);
        }
        if let Some(parent) = old.parent_node() {
            parent.replace_child(&fresh, &old)?;
        }
        Ok(fresh)
    }

    /// Pre-creates an opaque, non-MSAA, high-performance WebGL2 context on `canvas` before `eframe`
    /// calls `getContext("webgl2")`. Per the HTML canvas spec, subsequent `getContext("webgl2")`
    /// calls return this same context with our fast attributes intact (skipping compositor alpha
    /// blending, 4x MSAA resolve, depth, and stencil buffers on a 2D UI canvas).
    fn configure_fast_webgl2(canvas: &HtmlCanvasElement) -> Option<String> {
        let attrs = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&attrs, &JsValue::from_str("alpha"), &JsValue::FALSE);
        let _ = js_sys::Reflect::set(&attrs, &JsValue::from_str("antialias"), &JsValue::FALSE);
        let _ = js_sys::Reflect::set(&attrs, &JsValue::from_str("depth"), &JsValue::FALSE);
        let _ = js_sys::Reflect::set(&attrs, &JsValue::from_str("stencil"), &JsValue::FALSE);
        let _ = js_sys::Reflect::set(
            &attrs,
            &JsValue::from_str("preserveDrawingBuffer"),
            &JsValue::FALSE,
        );
        let _ = js_sys::Reflect::set(
            &attrs,
            &JsValue::from_str("powerPreference"),
            &JsValue::from_str("high-performance"),
        );

        let gl: WebGl2RenderingContext = canvas
            .get_context_with_context_options("webgl2", &attrs)
            .ok()
            .flatten()?
            .dyn_into()
            .ok()?;

        if let Ok(Some(ext)) = gl.get_extension("WEBGL_debug_renderer_info")
            && let Ok(val) = gl.get_parameter(WebglDebugRendererInfo::UNMASKED_RENDERER_WEBGL)
            && let Some(name) = val.as_string()
        {
            let _ = ext;
            if !name.trim().is_empty() {
                return Some(name);
            }
        }
        gl.get_parameter(WebGl2RenderingContext::RENDERER)
            .ok()
            .and_then(|v| v.as_string())
            .filter(|s| !s.trim().is_empty())
    }

    fn make_webgpu_options() -> eframe::WebOptions {
        let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
        setup.instance_descriptor.backends = wgpu::Backends::BROWSER_WEBGPU;
        let mut options = eframe::WebOptions::default();
        options.renderer = eframe::Renderer::Wgpu;
        options.dithering = false;
        options.wgpu_options.wgpu_setup = egui_wgpu::WgpuSetup::CreateNew(setup);
        options
    }

    fn make_webgl2_options() -> eframe::WebOptions {
        let mut options = eframe::WebOptions::default();
        options.renderer = eframe::Renderer::Glow;
        options.webgl_context_option = eframe::WebGlContextOption::WebGl2;
        options.dithering = false;
        options
    }

    fn js_value_to_string(err: &JsValue) -> String {
        err.as_string().unwrap_or_else(|| format!("{err:?}"))
    }

    async fn start_webgpu(
        canvas: HtmlCanvasElement,
        initial_url: String,
        same_origin_url: Option<String>,
        demo: bool,
        theme: ThemeMode,
    ) -> Result<String, JsValue> {
        let runner = eframe::WebRunner::new();
        let result = runner
            .start(
                canvas,
                make_webgpu_options(),
                Box::new(move |cc| {
                    let adapter = cc
                        .wgpu_render_state
                        .as_ref()
                        .map(|rs| rs.adapter.get_info().name)
                        .filter(|name| !name.trim().is_empty());
                    let backend = GraphicsBackend::WebGpu { adapter };
                    Ok(Box::new(
                        TpuiWebApp::new(
                            cc.egui_ctx.clone(),
                            backend,
                            initial_url,
                            same_origin_url,
                        )
                        .with_demo(demo)
                        .with_theme(theme),
                    ))
                }),
            )
            .await;

        match result {
            Ok(()) => Ok(GraphicsBackend::WebGpu { adapter: None }
                .short_label()
                .to_owned()),
            Err(err) => {
                runner.destroy();
                Err(err)
            }
        }
    }

    async fn start_webgl2(
        canvas: HtmlCanvasElement,
        initial_url: String,
        same_origin_url: Option<String>,
        demo: bool,
        theme: ThemeMode,
        fallback_reason: Option<String>,
    ) -> Result<String, JsValue> {
        let gl_renderer = configure_fast_webgl2(&canvas);
        let runner = eframe::WebRunner::new();
        let backend = GraphicsBackend::WebGl2 {
            renderer: gl_renderer,
            fallback_reason,
        };
        let backend_label = backend.short_label().to_owned();

        let result = runner
            .start(
                canvas,
                make_webgl2_options(),
                Box::new(move |cc| {
                    Ok(Box::new(
                        TpuiWebApp::new(
                            cc.egui_ctx.clone(),
                            backend,
                            initial_url,
                            same_origin_url,
                        )
                        .with_demo(demo)
                        .with_theme(theme),
                    ))
                }),
            )
            .await;

        match result {
            Ok(()) => Ok(backend_label),
            Err(err) => {
                runner.destroy();
                Err(err)
            }
        }
    }

    /// Starts TPUI Web on the given `<canvas>` element ID.
    ///
    /// Defaults to fast opaque WebGL2 (`glow`) to avoid WebGPU swapchain/fallback stalls across
    /// browsers, falling back to WebGPU if WebGL2 is unavailable. Respects `?renderer=webgpu` and
    /// `?renderer=webgl2`. Returns the active backend name (`"WebGL2"` or `"WebGPU"`).
    #[wasm_bindgen]
    pub async fn start_tpui_web(canvas_id: &str) -> Result<String, JsValue> {
        eframe::WebLogger::init(log::LevelFilter::Warn).ok();

        let window = web_sys::window().ok_or_else(|| JsValue::from_str("No browser Window"))?;
        let document = window
            .document()
            .ok_or_else(|| JsValue::from_str("No browser Document"))?;

        let location = window.location();
        let protocol = location.protocol().unwrap_or_default();
        let host = location.host().unwrap_or_default();
        let search = location.search().unwrap_or_default();

        let same_origin_url = derive_same_origin_ws_url(&protocol, &host);
        let initial_url = resolve_initial_ws_url(&protocol, &host, &search);
        let preference = resolve_renderer_preference(&search);
        let demo = wants_demo(&search);
        let initial_theme = resolve_initial_theme(&search);
        let has_webgpu = browser_has_webgpu(&window);

        if preference == RendererPreference::WebGpuOnly {
            if !has_webgpu {
                return Err(JsValue::from_str(
                    "WebGPU was requested via ?renderer=webgpu, but navigator.gpu is unavailable in this browser.",
                ));
            }
            let canvas = get_canvas(&document, canvas_id)?;
            return start_webgpu(canvas, initial_url, same_origin_url, demo, initial_theme)
                .await
                .map_err(|err| {
                    JsValue::from_str(&format!(
                        "WebGPU initialization failed (fallback disabled by ?renderer=webgpu): {}",
                        js_value_to_string(&err)
                    ))
                });
        }

        // Default (`Auto`) and `WebGl2Only`: start directly on fast opaque WebGL2.
        let canvas = get_canvas(&document, canvas_id)?;
        match start_webgl2(
            canvas,
            initial_url.clone(),
            same_origin_url.clone(),
            demo,
            initial_theme,
            None,
        )
        .await
        {
            Ok(label) => Ok(label),
            Err(gl_err) => {
                if preference == RendererPreference::WebGl2Only || !has_webgpu {
                    return Err(gl_err);
                }
                log::warn!(
                    "WebGL2 unavailable, falling back to WebGPU: {}",
                    js_value_to_string(&gl_err)
                );
                let fresh = recreate_canvas(&document, canvas_id)?;
                start_webgpu(fresh, initial_url, same_origin_url, demo, initial_theme).await
            }
        }
    }
}

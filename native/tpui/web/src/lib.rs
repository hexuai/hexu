//! Experimental WebAssembly (`wasm32-unknown-unknown`) browser target for TPUI.
//!
//! Renders an `egui` workspace UI onto an HTML `<canvas>` using `eframe` with native WebGPU
//! preferred and automatic fallback to WebGL2, connecting over same-origin WebSocket to a Paseo
//! daemon.

pub mod app;
pub mod demo;
pub mod protocol;
pub mod session;
pub mod theme;
pub mod transport;
pub mod url_util;

/// Active browser graphics backend reported in the UI top bar.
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
                    text.push_str("\nWebGPU fallback: ");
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
    use crate::url_util::{
        RendererPreference, derive_same_origin_ws_url, resolve_initial_ws_url,
        resolve_renderer_preference, wants_demo,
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

    /// Replaces the `<canvas>` node with a clean clone before falling back from WebGPU to WebGL2
    /// so a previously attempted rendering context does not block `getContext("webgl2")`.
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

    fn detect_webgl_renderer(canvas: &HtmlCanvasElement) -> Option<String> {
        let gl: WebGl2RenderingContext = canvas
            .get_context("webgl2")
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
        options.wgpu_options.wgpu_setup = egui_wgpu::WgpuSetup::CreateNew(setup);
        options
    }

    fn make_webgl2_options() -> eframe::WebOptions {
        let mut options = eframe::WebOptions::default();
        options.renderer = eframe::Renderer::Glow;
        options
    }

    fn js_value_to_string(err: &JsValue) -> String {
        err.as_string().unwrap_or_else(|| format!("{err:?}"))
    }

    /// Starts TPUI Web on the given `<canvas>` element ID.
    ///
    /// Tries WebGPU first when supported by the browser, then falls back cleanly to WebGL2.
    /// Returns the active backend name (`"WebGPU"` or `"WebGL2"`).
    #[wasm_bindgen]
    pub async fn start_tpui_web(canvas_id: &str) -> Result<String, JsValue> {
        eframe::WebLogger::init(log::LevelFilter::Info).ok();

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
        let has_webgpu = browser_has_webgpu(&window);

        let mut fallback_reason: Option<String> = None;

        if preference != RendererPreference::WebGl2Only {
            if has_webgpu {
                let canvas = get_canvas(&document, canvas_id)?;
                let runner = eframe::WebRunner::new();
                let url_for_app = initial_url.clone();
                let same_origin_for_app = same_origin_url.clone();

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
                                    url_for_app,
                                    same_origin_for_app,
                                )
                                .with_demo(demo),
                            ))
                        }),
                    )
                    .await;

                match result {
                    Ok(()) => {
                        return Ok(GraphicsBackend::WebGpu { adapter: None }
                            .short_label()
                            .to_owned());
                    }
                    Err(err) => {
                        let reason = js_value_to_string(&err);
                        runner.destroy();
                        if preference == RendererPreference::WebGpuOnly {
                            return Err(JsValue::from_str(&format!(
                                "WebGPU initialization failed (fallback disabled by ?renderer=webgpu): {reason}"
                            )));
                        }
                        log::warn!("WebGPU unavailable, falling back to WebGL2: {reason}");
                        fallback_reason = Some(reason);
                    }
                }
            } else if preference == RendererPreference::WebGpuOnly {
                return Err(JsValue::from_str(
                    "WebGPU was requested via ?renderer=webgpu, but navigator.gpu is unavailable in this browser.",
                ));
            } else {
                fallback_reason = Some("navigator.gpu is not available in this browser".into());
            }
        }

        // Fallback (or explicit WebGL2 selection) on a fresh canvas.
        let canvas = if fallback_reason.is_some() {
            recreate_canvas(&document, canvas_id)?
        } else {
            get_canvas(&document, canvas_id)?
        };
        let gl_renderer = detect_webgl_renderer(&canvas);
        let runner = eframe::WebRunner::new();
        let backend = GraphicsBackend::WebGl2 {
            renderer: gl_renderer,
            fallback_reason,
        };
        let backend_label = backend.short_label().to_owned();

        runner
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
                        .with_demo(demo),
                    ))
                }),
            )
            .await?;

        Ok(backend_label)
    }
}

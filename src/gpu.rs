//! Direct2D GPU 光栅化路径（feature `gpu`）。
//!
//! 走 `ID2D1DCRenderTarget`：把 Direct2D 直接绑到分层窗口的 DIB 内存 DC，由 D2D 画分区
//! 的填充与边框；失败（或无 `gpu` 特性 / 阴影开启）时 canvas 自动回退 tiny-skia CPU。
//! 文字徽章仍由 fontdue 在 CPU 上画（DWrite 未接）。

use crate::config::{Config, Rgba};
use crate::zones::Rect;
use windows::core::Interface;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;

pub struct Gpu {
    factory: ID2D1Factory,
    dc: ID2D1DCRenderTarget,
    rt: ID2D1RenderTarget,
}

fn fill_color(rgb: &str, fallback: Rgba, alpha: f64) -> D2D1_COLOR_F {
    let c = Rgba::parse(rgb, fallback);
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0) as f32,
    }
}

fn border_color(rgb: &str, fallback: Rgba) -> D2D1_COLOR_F {
    let c = Rgba::parse(rgb, fallback);
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

impl Gpu {
    pub fn new() -> Option<Self> {
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: Default::default(),
            };
            let dc: ID2D1DCRenderTarget = factory.CreateDCRenderTarget(&props).ok()?;
            let rt: ID2D1RenderTarget = dc.cast().ok()?;
            Some(Self { factory, dc, rt })
        }
    }

    /// 把未命中的分区（填充 + 边框）直接画进 DIB 的内存 DC；坐标相对 work。
    /// 返回 false 表示绑定或绘制失败，调用方应回退 CPU。
    pub fn render_base(
        &self,
        memdc: isize,
        w: i32,
        h: i32,
        work: Rect,
        zones: &[Rect],
        cfg: &Config,
    ) -> bool {
        unsafe {
            let rc = RECT { left: 0, top: 0, right: w, bottom: h };
            if self.dc.BindDC(HDC(memdc as *mut core::ffi::c_void), &rc).is_err() {
                return false;
            }
            self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.rt.BeginDraw();
            let clear = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
            self.rt.Clear(Some(&clear));

            let radius = cfg.canvas.radius.max(0.0) as f32;
            let fill = fill_color(
                &cfg.canvas.fill_color,
                Rgba::new(59, 130, 246, 255),
                cfg.canvas.opacity,
            );
            let fill_brush = self.rt.CreateSolidColorBrush(&fill, None).ok();
            let bw = cfg.canvas.border_width as f32;
            let border = border_color(&cfg.canvas.border_color, Rgba::new(255, 255, 255, 255));
            let border_brush = self.rt.CreateSolidColorBrush(&border, None).ok();

            for z in zones {
                let rect = D2D_RECT_F {
                    left: (z.l - work.l) as f32,
                    top: (z.t - work.t) as f32,
                    right: (z.r - work.l) as f32,
                    bottom: (z.b - work.t) as f32,
                };
                if let Some(b) = fill_brush.as_ref() {
                    if radius > 0.5 {
                        let rr = D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius };
                        let _ = self.rt.FillRoundedRectangle(&rr, b);
                    } else {
                        let _ = self.rt.FillRectangle(&rect, b);
                    }
                }
                if bw > 0.0 {
                    if let Some(b) = border_brush.as_ref() {
                        let half = bw / 2.0;
                        let r2 = D2D_RECT_F {
                            left: rect.left + half,
                            top: rect.top + half,
                            right: rect.right - half,
                            bottom: rect.bottom - half,
                        };
                        if radius > 0.5 {
                            let rr = D2D1_ROUNDED_RECT { rect: r2, radiusX: radius, radiusY: radius };
                            let _ = self.rt.DrawRoundedRectangle(&rr, b, bw, None);
                        } else {
                            let _ = self.rt.DrawRectangle(&r2, b, bw, None);
                        }
                    }
                }
            }
            self.rt.EndDraw(None, None).is_ok()
        }
    }
}

pub fn probe() -> Option<String> {
    unsafe {
        let factory: ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: Default::default(),
        };
        let target: ID2D1DCRenderTarget = factory.CreateDCRenderTarget(&props).ok()?;
        let _ = &target;
        Some("Direct2D DC render target available".to_string())
    }
}

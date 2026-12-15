//! GPU 能力探测（feature `gpu`）。
//!
//! 当前版本的画布渲染统一走 CPU（tiny-skia）：
//!   * 命中切换实测 2µs、底图预热 95ms(1920×1080)，瓶颈不在光栅化；
//!   * 分层窗口最终是 UpdateLayeredWindow 的 CPU 位图，D2D 直接绑定 DIB 可行，
//!     但需要 `ID2D1RenderTarget::CreateSolidColorBrush` 这一层接口，
//!     在 windows 0.58 + GNU 工具链下未暴露（见 README「GPU」一节）。
//! 这里保留探测入口：`zonekit --gpu-probe` 会报告本机 D2D 是否可用，
//! 供后续把 GPU 光栅化接进来时判断环境。

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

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

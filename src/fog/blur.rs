//! Minimal WinRT effect description, equivalent to a Win2D GaussianBlurEffect.
//! Windows owns composition and sampling. No desktop capture or GPU readback.
use windows::{
    core::*,
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::*,
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL, HWND},
        Graphics::{Direct2D::CLSID_D2D1GaussianBlur, Dwm::*},
        System::WinRT::Graphics::Direct2D::*,
    },
    UI::Composition::*,
};

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Blur {
    source: IGraphicsEffectSource,
    sigma: f32,
}

impl IGraphicsEffectSource_Impl for Blur_Impl {}
impl IGraphicsEffect_Impl for Blur_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok("Blur".into())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for Blur_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }
    fn GetNamedPropertyMapping(
        &self,
        _: &PCWSTR,
        _: *mut u32,
        _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match i {
            0 => PropertyValue::CreateSingle(self.sigma)?.cast(),
            1 => PropertyValue::CreateUInt32(0)?.cast(), // speed
            2 => PropertyValue::CreateUInt32(1)?.cast(), // hard border
            _ => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        if i == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_INVALIDARG.into())
        }
    }
}

pub(super) fn backdrop(
    hwnd: HWND,
    comp: &Compositor,
    mask: &CompositionSurfaceBrush,
    dpi: f32,
) -> Result<CompositionMaskBrush> {
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &1i32 as *const _ as _, 4)?;
    }
    let name = HSTRING::from("Desktop");
    let description: IGraphicsEffect = Blur {
        source: CompositionEffectSourceParameter::Create(&name)?.cast()?,
        sigma: 7.0 * dpi,
    }
    .into();
    let effect = comp.CreateEffectFactory(&description)?.CreateBrush()?;
    effect.SetSourceParameter(&name, &comp.CreateHostBackdropBrush()?)?;
    let brush = comp.CreateMaskBrush()?;
    brush.SetSource(&effect)?;
    brush.SetMask(mask)?;
    Ok(brush)
}

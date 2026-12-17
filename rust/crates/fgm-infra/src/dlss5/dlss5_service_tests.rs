use super::*;

#[test]
fn maps_apis_to_proxy_modules() {
    assert_eq!(
        Dlss5Service::proxy_for(GraphicsApi::Dx12).unwrap(),
        "dxgi.dll"
    );
    assert_eq!(
        Dlss5Service::proxy_for(GraphicsApi::Dx11).unwrap(),
        "dxgi.dll"
    );
    assert_eq!(
        Dlss5Service::proxy_for(GraphicsApi::Dx9).unwrap(),
        "d3d9.dll"
    );
    assert!(Dlss5Service::proxy_for(GraphicsApi::Vulkan).is_err());
    assert_eq!(
        Dlss5Service::proxy_for(GraphicsApi::OpenGl).unwrap(),
        "opengl32.dll"
    );
    assert!(Dlss5Service::proxy_for(GraphicsApi::Unknown).is_err());
}

#[test]
fn enforces_proxy_compatibility_per_api() {
    assert_eq!(
        canonical_proxy(GraphicsApi::Dx12, "dxgi.dll"),
        Some("dxgi.dll")
    );
    assert_eq!(
        canonical_proxy(GraphicsApi::Dx12, "D3D12.DLL"),
        Some("d3d12.dll")
    );
    assert_eq!(canonical_proxy(GraphicsApi::Dx12, "d3d11.dll"), None);
    assert_eq!(canonical_proxy(GraphicsApi::Dx12, "d3d9.dll"), None);
    assert_eq!(
        canonical_proxy(GraphicsApi::Dx11, "dxgi.dll"),
        Some("dxgi.dll")
    );
    assert_eq!(
        canonical_proxy(GraphicsApi::Dx11, "d3d11.dll"),
        Some("d3d11.dll")
    );
    assert_eq!(canonical_proxy(GraphicsApi::Dx11, "d3d12.dll"), None);
    assert_eq!(
        canonical_proxy(GraphicsApi::Dx10, "dxgi.dll"),
        Some("dxgi.dll")
    );
    assert_eq!(
        canonical_proxy(GraphicsApi::Dx10, "d3d10.dll"),
        Some("d3d10.dll")
    );
    assert_eq!(
        canonical_proxy(GraphicsApi::Dx9, "d3d9.dll"),
        Some("d3d9.dll")
    );
    assert_eq!(canonical_proxy(GraphicsApi::Dx9, "dxgi.dll"), None);
    assert_eq!(
        canonical_proxy(GraphicsApi::OpenGl, "opengl32.dll"),
        Some("opengl32.dll")
    );
    assert_eq!(canonical_proxy(GraphicsApi::Vulkan, "dxgi.dll"), None);
}

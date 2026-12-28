//! Compiles the shader now, so the program needs no shader compiler in memory.
use std::{env, fs, path::Path};
use windows::core::PCSTR;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};

fn main() {
    println!("cargo:rerun-if-changed=src/glass.hlsl");
    let src = fs::read("src/glass.hlsl").unwrap();
    let out = env::var("OUT_DIR").unwrap();
    for (entry, target, file) in [("vs\0", "vs_5_0\0", "vs.cso"), ("ps\0", "ps_5_0\0", "ps.cso"), ("pane\0", "ps_5_0\0", "pane.cso"), ("drip\0", "ps_5_0\0", "drip.cso")] {
        let (mut code, mut err) = (None, None);
        let r = unsafe {
            D3DCompile(src.as_ptr().cast(), src.len(), PCSTR::null(), None, None, PCSTR(entry.as_ptr()), PCSTR(target.as_ptr()), D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut err))
        };
        let bytes = |b: &windows::Win32::Graphics::Direct3D::ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec() };
        if r.is_err() {
            panic!("{}", err.map(|e| String::from_utf8_lossy(&bytes(&e)).into_owned()).unwrap_or_default());
        }
        fs::write(Path::new(&out).join(file), bytes(&code.unwrap())).unwrap();
    }
}

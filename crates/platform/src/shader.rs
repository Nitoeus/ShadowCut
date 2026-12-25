use thiserror::Error;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::core::PCSTR;

#[derive(Debug, Error)]
#[error("a shader does not compile: {0}")]
pub struct ShaderError(String);

/// Compiled code for the GPU.
pub struct ShaderCode(ID3DBlob);

impl ShaderCode {
    /// Compiles the function `entry` of an HLSL source for a profile such as `ps_5_0`.
    pub fn compile(source: &str, entry: PCSTR, profile: PCSTR) -> Result<Self, ShaderError> {
        let (mut code, mut messages) = (None, None);
        let result = unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                None,
                None,
                None,
                entry,
                profile,
                0,
                0,
                &mut code,
                Some(&mut messages),
            )
        };
        match (result, code) {
            (Ok(()), Some(code)) => Ok(Self(code)),
            (result, _) => {
                let details = messages.map_or_else(String::new, |blob: ID3DBlob| {
                    String::from_utf8_lossy(Self(blob).bytes()).into_owned()
                });
                Err(ShaderError(format!("{result:?} {details}")))
            }
        }
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: the blob owns this many bytes for as long as it is borrowed.
        unsafe {
            std::slice::from_raw_parts(self.0.GetBufferPointer().cast(), self.0.GetBufferSize())
        }
    }
}

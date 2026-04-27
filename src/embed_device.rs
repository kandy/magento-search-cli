use fastembed::ExecutionProviderDispatch;
use ort::execution_providers::{CoreML, CUDA, CPU};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Device {
    /// Try CoreML (Apple Silicon/Metal) → CUDA → CPU
    Auto,
    /// CPU only
    Cpu,
    /// Apple CoreML / Neural Engine / Metal GPU
    Coreml,
    /// NVIDIA CUDA
    Cuda,
}

impl Default for Device {
    fn default() -> Self {
        Self::Cpu
    }
}

fn coreml_ep() -> CoreML {
    // Cache the compiled model so subsequent runs skip recompilation.
    // Without a cache dir, CoreML recompiles from ONNX on every process start (~60-90s).
    let cache_dir = dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(".magento-index")
        .join("coreml_cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    CoreML::default().with_model_cache_dir(cache_dir.to_string_lossy())
}

pub fn execution_providers(device: Device) -> Vec<ExecutionProviderDispatch> {
    match device {
        Device::Auto => vec![
            coreml_ep().into(),
            CUDA::default().into(),
            CPU::default().into(),
        ],
        Device::Coreml => vec![
            coreml_ep().into(),
            CPU::default().into(),
        ],
        Device::Cuda => vec![
            CUDA::default().into(),
            CPU::default().into(),
        ],
        Device::Cpu => vec![
            CPU::default().into(),
        ],
    }
}

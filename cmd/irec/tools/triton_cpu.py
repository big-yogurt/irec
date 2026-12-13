"""Start the CPU-only Triton test profile from a dedicated Python 3.12 environment."""

import argparse
import os
from pathlib import Path
import signal
import subprocess
import sys
import sysconfig
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8001)
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("Invalid port")
    packages = Path(sysconfig.get_path("purelib"))
    triton = packages / "pytriton/tritonserver"
    version = f"{sys.version_info.major}.{sys.version_info.minor}"
    with TemporaryDirectory(prefix="irec-triton-") as directory:
        root = Path(directory)
        backend = root / "backends/python"
        backend.mkdir(parents=True)
        for name in ("libtriton_python.so", "triton_python_backend_utils.py"):
            (backend / name).symlink_to((triton / "backends/python" / name).resolve(strict=True))
        stub = triton / "python_backend_stubs" / version / "triton_python_backend_stub"
        (backend / stub.name).symlink_to(stub.resolve(strict=True))
        model = root / "models/unet/1"
        model.mkdir(parents=True)
        (model.parent / "config.pbtxt").symlink_to(ROOT / "triton/unet/config.pbtxt")
        (model / "model.py").write_bytes((ROOT / "triton/unet/1/model.py").read_bytes())
        (model / "model.onnx").symlink_to((ROOT / "model/model.onnx").resolve(strict=True))
        # The embedded Python stub has its own import path, independent of the client.
        for name in ("onnxruntime", "numpy", "numpy.libs"):
            (model / name).symlink_to((packages / name).resolve(strict=True))
        for module in Path(sysconfig.get_config_var("DESTSHARED")).glob("*.so"):
            (model / module.name).symlink_to(module)
        env = os.environ.copy()
        env["PYTHONHOME"] = sys.base_prefix
        env["LD_LIBRARY_PATH"] = os.pathsep.join(
            [str(Path(sys.base_prefix) / "lib"), str(packages / "nvidia_pytriton.libs")])
        command = [triton / "bin/tritonserver", f"--model-repository={root}/models",
                   f"--backend-directory={root}/backends", "--grpc-address=127.0.0.1",
                   f"--grpc-port={args.port}", "--allow-http=false", "--allow-metrics=false",
                   "--exit-on-error=true"]
        with subprocess.Popen(command, env=env) as server:
            def stop(signum, frame):
                server.terminate()

            signal.signal(signal.SIGTERM, stop)
            signal.signal(signal.SIGINT, stop)
            raise SystemExit(server.wait())


if __name__ == "__main__":
    main()

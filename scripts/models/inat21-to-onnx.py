"""Makes the Birds model folder Owlbum adds with "Add from this computer".

Downloads EVA02-Large fine-tuned on iNaturalist 2021 from Hugging Face
(timm, CC-BY-NC-4.0), exports it to one ONNX file, checks the ONNX file
gives the same answers as the original, and writes the folder:

    model.onnx   the model (about 1.3 GB)
    config.json  its 10,000 species names and picture settings
    README.md    the licence and where it came from

Needs Python 3.10 or newer and about 6 GB of free disk space while it runs.
Set it up once (a CPU-only PyTorch is enough):

    python -m venv venv
    venv\\Scripts\\python -m pip install torch --index-url https://download.pytorch.org/whl/cpu
    venv\\Scripts\\python -m pip install timm onnx onnxruntime huggingface_hub pillow

Then:

    venv\\Scripts\\python inat21-to-onnx.py C:\\Users\\me\\owlbum-birds-model

and in Owlbum, Settings > Photo tagging, add a Birds tagger and choose
Add from this computer with that folder.
"""

import argparse
import json
import shutil
import sys
from pathlib import Path

REPO = "timm/eva02_large_patch14_clip_336.merged2b_ft_inat21"
# The commit the conversion was checked with; a newer one may differ.
REVISION = "e3840d8ba7d93092d9c23dfb02b5df5d30917f79"

README = """---
license: cc-by-nc-4.0
base_model: {repo}
---

# EVA02-Large, iNaturalist 2021, ONNX

An ONNX export of [{repo}](https://huggingface.co/{repo}) (commit
{revision}), made for Owlbum by `scripts/models/inat21-to-onnx.py`.

- 10,000 species of the iNaturalist 2021 competition, about 1,500 of them
  birds. 92.05% top-1 and 98.01% top-5 on its validation set.
- Licence: CC-BY-NC-4.0, as the original. Free to use and share with
  credit, not for commercial use.
- Credit: EVA-02 (Fang et al., 2023, arXiv 2303.11331), fine-tuned by Ross
  Wightman for timm on the iNaturalist 2021 dataset (Van Horn et al.).
"""


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("folder", type=Path, help="where to write the model folder")
    parser.add_argument("--revision", default=REVISION, help="the model's commit")
    args = parser.parse_args()

    import numpy as np
    import onnxruntime as ort
    import timm
    import torch
    from huggingface_hub import hf_hub_download

    out: Path = args.folder
    out.mkdir(parents=True, exist_ok=True)
    onnx_path = out / "model.onnx"

    # The fused attention does not trace to ONNX; the plain one gives the
    # same numbers.
    timm.layers.set_fused_attn(False)

    print(f"Downloading {REPO} ...", flush=True)
    config_src = hf_hub_download(REPO, "config.json", revision=args.revision)
    weights = hf_hub_download(REPO, "model.safetensors", revision=args.revision)
    model = timm.create_model(
        "eva02_large_patch14_clip_336",
        pretrained=True,
        pretrained_cfg_overlay={"file": weights, "num_classes": 10000},
        num_classes=10000,
    ).eval()

    size = model.pretrained_cfg["input_size"]
    dummy = torch.randn(1, *size)
    print("Exporting to ONNX (a few minutes) ...", flush=True)
    with torch.inference_mode():
        torch.onnx.export(
            model,
            (dummy,),
            str(onnx_path),
            input_names=["pixel_values"],
            output_names=["logits"],
            dynamic_axes={"pixel_values": {0: "batch"}, "logits": {0: "batch"}},
            opset_version=17,
            do_constant_folding=True,
            dynamo=False,
        )
    stray = [p.name for p in out.iterdir() if p.name not in ("model.onnx", "config.json", "README.md")]
    if stray:
        print(f"Unexpected files beside the model: {stray}", file=sys.stderr)
        return 1

    print("Checking the ONNX file against the original ...", flush=True)
    session = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
    torch.manual_seed(0)
    worst = 0.0
    for _ in range(3):
        x = torch.randn(1, *size)
        with torch.inference_mode():
            want = model(x).numpy()
        got = session.run(None, {"pixel_values": x.numpy()})[0]
        worst = max(worst, float(np.abs(want - got).max()))
        if list(np.argsort(-want[0])[:5]) != list(np.argsort(-got[0])[:5]):
            print("The ONNX file's top 5 differs from the original's.", file=sys.stderr)
            return 1
    print(f"Same top 5; largest difference in a score {worst:.5f}.")

    shutil.copyfile(config_src, out / "config.json")
    with open(out / "config.json", encoding="utf-8") as f:
        labels = len(json.load(f).get("label_names", []))
    if labels != 10000:
        print(f"config.json has {labels} species names, not 10,000.", file=sys.stderr)
        return 1
    (out / "README.md").write_text(
        README.format(repo=REPO, revision=args.revision), encoding="utf-8"
    )
    mb = onnx_path.stat().st_size / 1e6
    print(f"Done: {out} (model.onnx {mb:.0f} MB). Add this folder in Owlbum.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

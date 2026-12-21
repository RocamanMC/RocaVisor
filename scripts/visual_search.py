"""
RocaVisor - Buscador visual local (CLIP ONNX) en proceso aparte.

Uso:
  python visual_search.py index  --folder <carpeta>
  python visual_search.py search --query  "<texto>" [--top 60] [--min-score 0.21]
  python visual_search.py status

- No se carga dentro de rocavisor.exe (el visor sigue pesando ~10 MB).
- Descarga el modelo cuantizado (~150 MB) solo la primera vez que se ejecuta.
- Índice incremental: ~2 KB por foto en %APPDATA%\\RocaVisor\\ai\\.
"""

import argparse
import html
import json
import os
import re
import sys
from pathlib import Path

import numpy as np
import onnxruntime as ort
from huggingface_hub import hf_hub_download
from PIL import Image

REPO_ID = "Xenova/clip-vit-base-patch32"
VISION_FILE = "onnx/vision_model_quantized.onnx"
TEXT_FILE = "onnx/text_model_quantized.onnx"
VOCAB_FILE = "vocab.json"
MERGES_FILE = "merges.txt"

SUPPORTED_EXTS = {".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tif", ".tiff"}
CLIP_MEAN = np.array([0.48145466, 0.4578275, 0.40821073], dtype=np.float32)
CLIP_STD = np.array([0.26862954, 0.26130258, 0.27577711], dtype=np.float32)

# Pequeño diccionario ES->EN para mejorar consultas cotidianas en español con CLIP
ES_EN_MAP = {
    "perro": "dog",
    "perros": "dogs",
    "gato": "cat",
    "gatos": "cats",
    "playa": "beach",
    "mar": "sea",
    "oceano": "ocean",
    "coche": "car",
    "auto": "car",
    "carro": "car",
    "moto": "motorcycle",
    "bici": "bicycle",
    "bicicleta": "bicycle",
    "casa": "house",
    "habitacion": "room",
    "calle": "street",
    "ciudad": "city",
    "cielo": "sky",
    "nube": "cloud",
    "nubes": "clouds",
    "sol": "sun",
    "luna": "moon",
    "noche": "night",
    "atardecer": "sunset",
    "amanecer": "sunrise",
    "montana": "mountain",
    "bosque": "forest",
    "arbol": "tree",
    "flor": "flower",
    "flores": "flowers",
    "nieve": "snow",
    "lluvia": "rain",
    "fuego": "fire",
    "agua": "water",
    "comida": "food",
    "pizza": "pizza",
    "hamburguesa": "burger",
    "cafe": "coffee",
    "persona": "person",
    "personas": "people",
    "cara": "face",
    "gente": "people",
    "amigo": "friend",
    "amigos": "friends",
    "familia": "family",
    "captura": "screenshot",
    "pantalla": "screen",
    "codigo": "code",
    "programa": "software",
    "terminal": "terminal",
    "documento": "document",
    "factura": "invoice",
    "texto": "text",
    "nota": "note",
    "mapa": "map",
    "juego": "video game",
    "videojuego": "video game",
    "minecraft": "minecraft",
    "meme": "meme",
    "dibujo": "drawing",
    "ilustracion": "illustration",
    "icono": "icon",
    "logo": "logo",
    "interfaz": "user interface",
    "menu": "menu",
    "ajustes": "settings",
    "rojo": "red",
    "azul": "blue",
    "verde": "green",
    "amarillo": "yellow",
    "negro": "black",
    "blanco": "white",
    "gris": "gray",
    "morado": "purple",
    "rosa": "pink",
    "naranja": "orange",
    "en": "in",
    "la": "the",
    "el": "the",
    "de": "of",
    "un": "a",
    "una": "a",
    "con": "with",
}


def ai_dir() -> Path:
    base = os.environ.get("APPDATA") or os.environ.get("HOME") or str(Path.home())
    d = Path(base) / "RocaVisor" / "ai"
    d.mkdir(parents=True, exist_ok=True)
    return d


def model_cache_dir() -> Path:
    d = ai_dir() / "clip_vit_b32"
    d.mkdir(parents=True, exist_ok=True)
    return d


def index_paths() -> tuple[Path, Path]:
    d = ai_dir()
    return d / "clip_meta.json", d / "clip_embeddings.npy"


def ensure_model_files() -> dict[str, str]:
    cache = str(model_cache_dir())
    paths = {}
    for key, filename in [
        ("vision", VISION_FILE),
        ("text", TEXT_FILE),
        ("vocab", VOCAB_FILE),
        ("merges", MERGES_FILE),
    ]:
        paths[key] = hf_hub_download(
            repo_id=REPO_ID,
            filename=filename,
            local_dir=cache,
        )
    return paths


def is_model_ready() -> bool:
    cache = model_cache_dir()
    return all((cache / f).exists() for f in (VISION_FILE, TEXT_FILE, VOCAB_FILE, MERGES_FILE))


# ---- Tokenizador CLIP BPE puro en Python (sin librerías extra) ----
def bytes_to_unicode() -> dict[int, str]:
    bs = (
        list(range(ord("!"), ord("~") + 1))
        + list(range(ord("¡"), ord("¬") + 1))
        + list(range(ord("®"), ord("ÿ") + 1))
    )
    cs = bs[:]
    n = 0
    for b in range(256):
        if b not in bs:
            bs.append(b)
            cs.append(256 + n)
            n += 1
    return dict(zip(bs, [chr(c) for c in cs]))


class SimpleClipTokenizer:
    def __init__(self, vocab_path: str, merges_path: str):
        self.byte_encoder = bytes_to_unicode()
        with open(vocab_path, "r", encoding="utf-8") as f:
            self.encoder = json.load(f)
        with open(merges_path, "r", encoding="utf-8") as f:
            merges = f.read().splitlines()[1:49152 - 256 - 2 + 1]
        self.bpe_ranks = dict(zip([tuple(m.split()) for m in merges], range(len(merges))))
        self.cache = {
            "<|startoftext|>": "<|startoftext|>",
            "<|endoftext|>": "<|endoftext|>",
        }
        self.pat = re.compile(
            r"""<\|startoftext\|>|<\|endoftext\|>|'s|'t|'re|'ve|'m|'ll|'d|[A-Za-z]+|[0-9]|[^\sA-Za-z0-9]+""",
            re.IGNORECASE,
        )
        self.sot = self.encoder.get("<|startoftext|>", 49406)
        self.eot = self.encoder.get("<|endoftext|>", 49407)

    @staticmethod
    def _get_pairs(word: tuple[str, ...]) -> set[tuple[str, str]]:
        pairs = set()
        prev = word[0]
        for ch in word[1:]:
            pairs.add((prev, ch))
            prev = ch
        return pairs

    def _bpe(self, token: str) -> str:
        if token in self.cache:
            return self.cache[token]
        word = tuple(token[:-1]) + (token[-1] + "</w>",)
        pairs = self._get_pairs(word)
        if not pairs:
            return token + "</w>"
        while True:
            bigram = min(pairs, key=lambda pair: self.bpe_ranks.get(pair, float("inf")))
            if bigram not in self.bpe_ranks:
                break
            first, second = bigram
            new_word = []
            i = 0
            while i < len(word):
                try:
                    j = word.index(first, i)
                except ValueError:
                    new_word.extend(word[i:])
                    break
                new_word.extend(word[i:j])
                i = j
                if word[i] == first and i < len(word) - 1 and word[i + 1] == second:
                    new_word.append(first + second)
                    i += 2
                else:
                    new_word.append(word[i])
                    i += 1
            word = tuple(new_word)
            if len(word) == 1:
                break
            pairs = self._get_pairs(word)
        out = " ".join(word)
        self.cache[token] = out
        return out

    def encode(self, text: str, max_len: int = 77) -> tuple[np.ndarray, np.ndarray]:
        text = html.unescape(text)
        text = re.sub(r"\s+", " ", text).strip().lower()
        tokens = [self.sot]
        for m in re.findall(self.pat, text):
            encoded = "".join(self.byte_encoder[b] for b in m.encode("utf-8"))
            for bpe_tok in self._bpe(encoded).split(" "):
                if bpe_tok in self.encoder:
                    tokens.append(self.encoder[bpe_tok])
        tokens.append(self.eot)
        if len(tokens) > max_len:
            tokens = tokens[:max_len]
            tokens[-1] = self.eot
        mask = [1] * len(tokens)
        pad = max_len - len(tokens)
        tokens.extend([0] * pad)
        mask.extend([0] * pad)
        return (
            np.array([tokens], dtype=np.int64),
            np.array([mask], dtype=np.int64),
        )


def strip_accents_simple(s: str) -> str:
    return (
        s.lower()
        .replace("á", "a")
        .replace("é", "e")
        .replace("í", "i")
        .replace("ó", "o")
        .replace("ú", "u")
        .replace("ñ", "n")
    )


def expand_query_es_en(query: str) -> list[str]:
    clean = strip_accents_simple(query).strip()
    words = re.findall(r"[a-z0-9]+", clean)
    translated = [ES_EN_MAP.get(w, w) for w in words]
    en_query = " ".join(translated).strip()
    variants = [query.strip()]
    if en_query and en_query != query.strip().lower():
        variants.append(en_query)
        variants.append(f"a photo of {en_query}")
    else:
        variants.append(f"a photo of {query.strip()}")
    return list(dict.fromkeys(v for v in variants if v))


def preprocess_image(path: Path) -> np.ndarray:
    with Image.open(path) as img:
        img = img.convert("RGB")
        # Resize shorter side to 224 and center-crop 224x224
        w, h = img.size
        scale = 224.0 / min(w, h)
        nw, nh = max(224, int(round(w * scale))), max(224, int(round(h * scale)))
        img = img.resize((nw, nh), Image.Resampling.BICUBIC)
        left = (nw - 224) // 2
        top = (nh - 224) // 2
        img = img.crop((left, top, left + 224, top + 224))
        arr = np.asarray(img, dtype=np.float32) / 255.0
        arr = (arr - CLIP_MEAN) / CLIP_STD
        arr = np.transpose(arr, (2, 0, 1))
        return np.expand_dims(arr, axis=0)


def normalize_vec(v: np.ndarray) -> np.ndarray:
    norm = np.linalg.norm(v, axis=-1, keepdims=True)
    return v / np.maximum(norm, 1e-8)


def load_index() -> tuple[dict, np.ndarray]:
    meta_path, emb_path = index_paths()
    if not meta_path.exists() or not emb_path.exists():
        return {}, np.zeros((0, 512), dtype=np.float32)
    try:
        with open(meta_path, "r", encoding="utf-8") as f:
            meta = json.load(f)
        embs = np.load(emb_path)
        if embs.ndim != 2 or embs.shape[1] != 512:
            return {}, np.zeros((0, 512), dtype=np.float32)
        return meta, embs.astype(np.float32)
    except Exception:
        return {}, np.zeros((0, 512), dtype=np.float32)


def save_index(meta: dict, embs: np.ndarray) -> None:
    meta_path, emb_path = index_paths()
    tmp_meta = meta_path.with_suffix(".json.tmp")
    tmp_emb = emb_path.with_suffix(".npy.tmp")
    with open(tmp_meta, "w", encoding="utf-8") as f:
        json.dump(meta, f, ensure_ascii=False)
    np.save(tmp_emb, embs.astype(np.float16))
    # np.save añade .npy si no termina en .npy
    saved_emb = tmp_emb if tmp_emb.exists() else Path(str(tmp_emb) + ".npy")
    os.replace(tmp_meta, meta_path)
    os.replace(saved_emb, emb_path)


def cmd_status() -> None:
    meta, _ = load_index()
    print(json.dumps({"model_ready": is_model_ready(), "indexed_count": len(meta)}))


def cmd_index(folder: str) -> None:
    root = Path(folder)
    if not root.exists():
        print(f"ERROR La carpeta no existe: {folder}", file=sys.stderr, flush=True)
        sys.exit(1)

    print("PROGRESS 0/0", flush=True)
    model_paths = ensure_model_files()
    sess = ort.InferenceSession(model_paths["vision"], providers=["CPUExecutionProvider"])
    in_name = sess.get_inputs()[0].name

    meta, embs = load_index()
    files = sorted(
        [p for p in root.iterdir() if p.is_file() and p.suffix.lower() in SUPPORTED_EXTS]
    )
    total = len(files)
    processed = 0
    skipped = 0
    new_vecs = []

    for i, path in enumerate(files, start=1):
        key = str(path.resolve()).lower()
        st = path.stat()
        size = int(st.st_size)
        mtime = int(st.st_mtime)
        prev = meta.get(key)
        if prev and prev.get("size") == size and prev.get("mtime") == mtime:
            skipped += 1
            continue
        try:
            inp = preprocess_image(path)
            out = sess.run(None, {in_name: inp})[0]
            vec = normalize_vec(out[0].astype(np.float32))
            if prev is not None and 0 <= prev.get("idx", -1) < embs.shape[0]:
                embs[prev["idx"]] = vec
                meta[key] = {"path": str(path), "size": size, "mtime": mtime, "idx": prev["idx"]}
            else:
                idx = embs.shape[0] + len(new_vecs)
                new_vecs.append(vec)
                meta[key] = {"path": str(path), "size": size, "mtime": mtime, "idx": idx}
            processed += 1
        except Exception:
            pass
        print(f"PROGRESS {i}/{total}", flush=True)

    if new_vecs:
        stacked = np.vstack(new_vecs).astype(np.float32)
        embs = np.vstack([embs, stacked]) if embs.shape[0] > 0 else stacked
    if processed > 0 or not index_paths()[0].exists():
        save_index(meta, embs)

    print(f"DONE total={total} processed={processed} skipped={skipped} indexed={len(meta)}", flush=True)


def cmd_search(query: str, top: int, min_score: float) -> None:
    meta, embs = load_index()
    if not meta or embs.shape[0] == 0:
        print("[]")
        return

    model_paths = ensure_model_files()
    tok = SimpleClipTokenizer(model_paths["vocab"], model_paths["merges"])
    sess = ort.InferenceSession(model_paths["text"], providers=["CPUExecutionProvider"])
    in_names = [i.name for i in sess.get_inputs()]

    variants = expand_query_es_en(query)
    q_vecs = []
    for v in variants:
        ids, mask = tok.encode(v)
        feeds = {}
        for name in in_names:
            if "mask" in name:
                feeds[name] = mask
            else:
                feeds[name] = ids
        out = sess.run(None, feeds)[0]
        q_vecs.append(normalize_vec(out[0].astype(np.float32)))

    q_mean = normalize_vec(np.mean(np.vstack(q_vecs), axis=0))
    scores = embs @ q_mean

    results = []
    for entry in meta.values():
        idx = entry.get("idx", -1)
        if 0 <= idx < scores.shape[0]:
            sc = float(scores[idx])
            if sc >= min_score:
                results.append({"path": entry["path"], "score": round(sc, 4)})

    results.sort(key=lambda x: x["score"], reverse=True)
    print(json.dumps(results[:top], ensure_ascii=False))


def main() -> None:
    parser = argparse.ArgumentParser(description="RocaVisor CLIP visual search helper")
    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("status")

    p_idx = sub.add_parser("index")
    p_idx.add_argument("--folder", required=True)

    p_srch = sub.add_parser("search")
    p_srch.add_argument("--query", required=True)
    p_srch.add_argument("--top", type=int, default=80)
    p_srch.add_argument("--min-score", type=float, default=0.20)

    args = parser.parse_args()
    if args.cmd == "status":
        cmd_status()
    elif args.cmd == "index":
        cmd_index(args.folder)
    elif args.cmd == "search":
        cmd_search(args.query, args.top, args.min_score)


if __name__ == "__main__":
    main()

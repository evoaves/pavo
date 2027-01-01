"""Tạo ảnh mẫu cho `tests/image_jpeg.rs`. Chỉ chạy tay; tệp kết quả nằm trong repo.

Cần Pillow, numpy và opencv-python. Đã chạy với Pillow 12.1.1 (libjpeg-turbo) và OpenCV 4.13.

Ảnh gốc là hình tổng hợp, không lấy từ đâu. Mỗi `X.jpg` có `X.png` cạnh nó: kết quả giải mã của Pillow, làm tham chiếu.

    python generate.py                  ảnh nhỏ, vào thư mục này
    python generate.py --large THƯ_MỤC  ảnh 2048 x 2048 để đo thời gian và so trên diện rộng; không đưa vào repo
"""
import io
import sys
from pathlib import Path

import cv2
import numpy as np
from PIL import Image


def picture(width, height):
    """Chuyển màu, hình tròn cạnh gắt, sọc mảnh và một ít nhiễu."""
    y, x = np.mgrid[0:height, 0:width].astype(np.float64)
    u, v = x / width, y / height
    rgb = np.stack([255 * u, 255 * v, 255 * (1 - u)], axis=-1)
    disc = (u - 0.35) ** 2 + (v - 0.5) ** 2 < 0.06
    rgb[disc] = [230, 40, 60]
    band = (v > 0.7) & ((x // 3) % 2 == 0)
    rgb[band] = [20, 90, 200]
    noise = np.random.default_rng(7).normal(0, 4, (height, width, 1))
    return np.clip(rgb + noise, 0, 255).astype(np.uint8)


def pillow(image, **options):
    out = io.BytesIO()
    Image.fromarray(image).save(out, "JPEG", **options)
    return out.getvalue()


def opencv(image, sampling, **options):
    flags = [cv2.IMWRITE_JPEG_QUALITY, 85, cv2.IMWRITE_JPEG_SAMPLING_FACTOR, sampling]
    for name, value in options.items():
        flags += [getattr(cv2, "IMWRITE_JPEG_" + name), value]
    ok, data = cv2.imencode(".jpg", cv2.cvtColor(image, cv2.COLOR_RGB2BGR), flags)
    assert ok
    return data.tobytes()


def segments(data):
    """(marker, đoạn kể cả marker) tới SOS; sau đó là dữ liệu nén, không kèm EOI."""
    at, found = 2, []
    while True:
        marker = data[at + 1]
        size = int.from_bytes(data[at + 2 : at + 4], "big") + 2
        found.append((marker, data[at : at + size]))
        at += size
        if marker == 0xDA:
            return found, data[at:-2]


def separate_scans(image):
    """Ảnh tuần tự 4:2:0, mỗi thành phần một lượt quét: ghép ba tệp xám có cùng bảng."""
    height, width = image.shape[:2]
    planes = Image.fromarray(image).convert("YCbCr").split()
    half = ((width + 1) // 2, (height + 1) // 2)
    planes = [planes[0], *(p.resize(half, Image.Resampling.BOX) for p in planes[1:])]
    out, scans = b"\xff\xd8", b""
    for index, plane in enumerate(planes, start=1):
        head, body = segments(pillow(np.asarray(plane), quality=85))
        if index == 1:
            out += b"".join(part for marker, part in head if marker in (0xE0, 0xDB, 0xC4))
            size = height.to_bytes(2, "big") + width.to_bytes(2, "big")
            out += b"\xff\xc0\x00\x11\x08" + size + b"\x03\x01\x22\x00\x02\x11\x00\x03\x11\x00"
        scans += b"\xff\xda\x00\x08\x01" + bytes([index]) + b"\x00\x00\x3f\x00" + body
    return out + scans + b"\xff\xd9"


def write(folder, name, data):
    (folder / f"{name}.jpg").write_bytes(data)
    reference = Image.open(io.BytesIO(data))
    reference.save(folder / f"{name}.png", optimize=True)
    print(name, len(data), reference.mode, (folder / f"{name}.png").stat().st_size)


def small(folder):
    image = picture(45, 35)
    grey = np.asarray(Image.fromarray(image).convert("L"))
    write(folder, "grey", pillow(grey, quality=85))
    write(folder, "grey_progressive", pillow(grey, quality=85, progressive=True))
    for name in ("444", "422", "420", "440", "411"):
        sampling = getattr(cv2, f"IMWRITE_JPEG_SAMPLING_FACTOR_{name}")
        write(folder, name, opencv(image, sampling))
        write(folder, f"{name}_progressive", opencv(image, sampling, PROGRESSIVE=1))
    write(folder, "420_restart", pillow(image, quality=85, restart_marker_blocks=2))
    write(folder, "420_progressive_restart", pillow(image, quality=85, progressive=True, restart_marker_blocks=1))
    write(folder, "420_separate", separate_scans(image))
    write(folder, "444_low_quality", pillow(image, quality=12, subsampling=0))
    write(folder, "444_high_quality", pillow(picture(19, 17), quality=100, subsampling=0))


def large(folder):
    folder.mkdir(parents=True, exist_ok=True)
    image = picture(2048, 2048)
    for name, subsampling in (("420", 2), ("444", 0)):
        for suffix, progressive in (("baseline", False), ("progressive", True)):
            data = pillow(image, quality=85, subsampling=subsampling, progressive=progressive)
            write(folder, f"{name}_{suffix}", data)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--large"]:
        large(Path(sys.argv[2]))
    else:
        small(Path(__file__).parent)

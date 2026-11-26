"""Create the input PDFs for the geometry and Acrobat checks."""

import sys
import zlib
from pathlib import Path


def stream(content, entries=b""):
    header = f"<< /Length {len(content)} ".encode() + entries + b" >>\nstream\n"
    return header + content + b"\nendstream"


def color_image():
    yellow, blue, red, white = (bytes.fromhex(color) for color in ("F2AF21", "156993", "B54A4A", "FFFFFF"))
    top = (yellow * 32 + blue * 32) * 32
    bottom = (red * 32 + white * 32) * 32
    return stream(
        zlib.compress(top + bottom),
        b"/Type /XObject /Subtype /Image /Width 64 /Height 64"
        b" /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode",
    )


def write_pdf(path, pages, content, image=None):
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        stream(content),
    ]
    resources = "/Font << /F1 3 0 R >>"
    if image is not None:
        objects.append(image)
        resources += f" /XObject << /Im1 {len(objects)} 0 R >>"
    first_page = len(objects) + 1
    kids = " ".join(f"{number} 0 R" for number in range(first_page, first_page + len(pages)))
    objects[1] = f"<< /Type /Pages /Kids [{kids}] /Count {len(pages)} >>".encode()
    objects.extend(
        (f"<< /Type /Page /Parent 2 0 R {page} /Contents 4 0 R "
         f"/Resources << {resources} >> >>").encode()
        for page in pages
    )
    data = bytearray(b"%PDF-1.6\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for number, obj in enumerate(objects, start=1):
        offsets.append(len(data))
        data.extend(f"{number} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(data)
    data.extend(f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode())
    for offset in offsets:
        data.extend(f"{offset:010} 00000 n \n".encode())
    data.extend(
        f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    )
    path.write_bytes(data)


def main(directory):
    directory.mkdir(parents=True, exist_ok=True)
    media = "/MediaBox [0 0 160 100]"
    crop = "/CropBox [20 15 120 65]"
    write_pdf(
        directory / "geometry.pdf",
        [media, f"{media} {crop}", f"{media} {crop} /Rotate 90", f"{media} {crop} /UserUnit 2"],
        b"1 0 0 rg 25 20 10 8 re f\n0 0 1 rg 85 45 20 10 re f\n",
    )
    write_pdf(
        directory / "input.pdf",
        ["/MediaBox [0 0 360 240]"] * 2,
        b"BT /F1 22 Tf 24 195 Td (Copy this text) Tj ET\n"
        b"q 72 0 0 72 24 90 cm /Im1 Do Q\n",
        image=color_image(),
    )


if __name__ == "__main__":
    main(Path(sys.argv[1]))

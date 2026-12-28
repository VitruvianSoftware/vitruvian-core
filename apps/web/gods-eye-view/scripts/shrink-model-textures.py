# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

'''Copy a .glb with its textures shrunk to fit a side in pixels.

    python3 scripts/shrink-model-textures.py <source.glb> <target.glb> <side>

A texture is held in GPU memory unpacked, at 4 bytes a pixel and a third more
for its mipmaps, however small its file is: 0.33 MB at 256 px, 0.08 at 128.
Geometry, nodes and materials are copied as they are. Needs Pillow.

The far copy of the space station (public/models/README.md):

    python3 scripts/shrink-model-textures.py public/models/iss.glb public/models/iss-far.glb 128
'''

import io
import json
import struct
import sys

import PIL.Image


def shrunk(chunk: bytes, side: int) -> bytes:
    '''The image file `chunk` as WebP, halved until neither side is over `side`.'''
    image = PIL.Image.open(io.BytesIO(chunk))
    factor = 1
    while max(image.size) / factor > side:
        factor *= 2
    if factor == 1:
        return chunk
    packed = io.BytesIO()
    # A box filter, as mipmaps are made.
    image.reduce(factor).save(packed, 'WEBP', quality=92, method=6)
    return packed.getvalue()


def main(source: str, target: str, side: int) -> None:
    '''Write `source` to `target` with its textures at most `side` pixels a side.'''
    with open(source, 'rb') as file:
        data = file.read()
    json_length = struct.unpack('<I', data[12:16])[0]
    model = json.loads(data[20:20 + json_length])
    binary = data[20 + json_length + 8:]

    textures = {image['bufferView'] for image in model['images']}
    out = bytearray()
    for index, view in enumerate(model['bufferViews']):
        start = view.get('byteOffset', 0)
        chunk = binary[start:start + view['byteLength']]
        if index in textures:
            chunk = shrunk(chunk, side)
        out.extend(b'\0' * (-len(out) % 4))
        view['byteOffset'] = len(out)
        view['byteLength'] = len(chunk)
        out.extend(chunk)
    out.extend(b'\0' * (-len(out) % 4))
    model['buffers'][0]['byteLength'] = len(out)

    text = json.dumps(model, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    total = 12 + 8 + len(text) + 8 + len(out)
    with open(target, 'wb') as file:
        file.write(struct.pack('<4sII', b'glTF', 2, total))
        file.write(struct.pack('<I4s', len(text), b'JSON') + text)
        file.write(struct.pack('<I4s', len(out), b'BIN\0') + out)


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2], int(sys.argv[3]))

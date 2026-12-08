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

"""Starlark rule assembling the self-contained vitruvian-hub extension folder."""

def _vitruvian_hub_folder_impl(ctx):
    out_dir = ctx.actions.declare_directory(ctx.attr.out_name)
    pkg_prefix = ctx.label.package + "/"
    upstream_prefix = pkg_prefix + "upstream/"

    inputs = [
        ctx.file.manifest,
        ctx.file.binary,
        ctx.file.license_file,
        ctx.file.notices_file,
    ] + ctx.files.upstream + ctx.files.helpers

    # Write a manifest mapping each upstream input path to its relative path inside out_dir/upstream.
    manifest_lines = []
    for f in ctx.files.upstream:
        short = f.short_path
        if short.startswith(upstream_prefix):
            rel = short[len(upstream_prefix):]
        elif "/upstream/" in short:
            rel = short.split("/upstream/", 1)[1]
        else:
            rel = f.basename
        manifest_lines.append("{}|{}".format(f.path, rel))

    map_file = ctx.actions.declare_file(ctx.label.name + "_upstream_map.txt")
    ctx.actions.write(
        output = map_file,
        content = "\n".join(manifest_lines) + "\n",
    )

    helper_lines = ["{}|{}".format(f.path, f.basename) for f in ctx.files.helpers]
    helper_file = ctx.actions.declare_file(ctx.label.name + "_helpers_map.txt")
    ctx.actions.write(
        output = helper_file,
        content = ("\n".join(helper_lines) + "\n") if helper_lines else "",
    )

    script = """set -euo pipefail
OUT="$1"
MANIFEST="$2"
BIN="$3"
LIC="$4"
NOTICES="$5"
MAP="$6"
HELPERS="$7"

rm -rf "$OUT"
mkdir -p "$OUT/bin" "$OUT/upstream"
cp -L "$MANIFEST" "$OUT/vitruvian-tool.json"
cp -L "$BIN" "$OUT/bin/tool"
chmod 755 "$OUT/bin/tool"
cp -L "$LIC" "$OUT/LICENSE"
cp -L "$NOTICES" "$OUT/THIRD_PARTY_NOTICES.md"

while IFS='|' read -r src name; do
  [ -n "$src" ] || continue
  cp -L "$src" "$OUT/bin/$name"
  chmod 755 "$OUT/bin/$name"
done < "$HELPERS"

while IFS='|' read -r src rel; do
  [ -n "$src" ] || continue
  dst="$OUT/upstream/$rel"
  mkdir -p "$(dirname "$dst")"
  cp -L "$src" "$dst"
done < "$MAP"
"""

    ctx.actions.run_shell(
        inputs = inputs + [map_file, helper_file],
        outputs = [out_dir],
        command = script,
        arguments = [
            out_dir.path,
            ctx.file.manifest.path,
            ctx.file.binary.path,
            ctx.file.license_file.path,
            ctx.file.notices_file.path,
            map_file.path,
            helper_file.path,
        ],
        mnemonic = "VitruvianHubFolder",
        progress_message = "Assembling Vitruvian Hub extension folder",
    )
    return [DefaultInfo(files = depset([out_dir]))]

vitruvian_hub_folder = rule(
    implementation = _vitruvian_hub_folder_impl,
    attrs = {
        "out_name": attr.string(default = "built/vitruvian-hub"),
        "manifest": attr.label(allow_single_file = True, mandatory = True),
        "binary": attr.label(allow_single_file = True, executable = True, cfg = "target", mandatory = True),
        "license_file": attr.label(allow_single_file = True, mandatory = True),
        "notices_file": attr.label(allow_single_file = True, mandatory = True),
        "upstream": attr.label_list(allow_files = True, mandatory = True),
        "helpers": attr.label_list(allow_files = True, default = []),
    },
)

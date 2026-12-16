# App icon sources

`app-icon-macos.svg` follows Apple's grid with an 824 px body on a 1024 px canvas. This keeps the mark the same size as other Dock icons. Run these commands to build `../icon.icns`, which `tauri dev` also uses in the Dock.

```sh
mkdir -p AppIcon.iconset
for s in 16 32 128 256 512; do
  nix shell nixpkgs#librsvg -c rsvg-convert -w $s -h $s app-icon-macos.svg -o AppIcon.iconset/icon_${s}x${s}.png
  nix shell nixpkgs#librsvg -c rsvg-convert -w $((s*2)) -h $((s*2)) app-icon-macos.svg -o AppIcon.iconset/icon_${s}x${s}@2x.png
done
iconutil -c icns AppIcon.iconset -o ../icon.icns
rm -r AppIcon.iconset
```

The Windows and Linux icons (`../icon.ico`, `../*.png`) stay full-bleed, as those platforms expect.

# Tipografías / Typefaces

- `Inter-Regular.otf`, `Inter-SemiBold.otf`: [Inter](https://rsms.me/inter/) (SIL OFL 1.1, `LICENSE-inter.txt`).
- `JetBrainsMono-Regular.ttf`: [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (`LICENSE-jetbrains-mono.txt`).
- `lucide-subset.ttf`: iconos de [Lucide](https://lucide.dev/) (`LICENSE-lucide.txt`).

Inter y JetBrains Mono están modificadas: conservan todos sus caracteres, pero
solo las funciones OpenType imprescindibles (`ccmp`, `locl`, `mark`, `mkmk` y,
en Inter, `kern`). egui prepara el «shaping» de cada trozo de texto con todas
las reglas de la fuente, y las alternativas y ligaduras opcionales (420 reglas
en JetBrains Mono) multiplicaban por tres el tiempo de maquetar texto.

Inter and JetBrains Mono are modified: they keep every character but only the
essential OpenType features (`ccmp`, `locl`, `mark`, `mkmk`, plus `kern` in
Inter). egui prepares the shaping of every text run with all of a font's rules,
and the optional alternates and ligatures (420 rules in JetBrains Mono) made
text layout three times slower.

Se generan con / Generated with [fontTools](https://github.com/fonttools/fonttools):

```bash
pyftsubset JetBrainsMono-Regular.ttf --unicodes='*' --layout-features='ccmp,locl,mark,mkmk' --name-IDs='*' --name-languages='*' --notdef-outline --output-file=JetBrainsMono-Regular.min.ttf
pyftsubset Inter-Regular.otf --unicodes='*' --layout-features='ccmp,locl,kern,mark,mkmk' --name-IDs='*' --name-languages='*' --notdef-outline --output-file=Inter-Regular.min.otf
pyftsubset Inter-SemiBold.otf --unicodes='*' --layout-features='ccmp,locl,kern,mark,mkmk' --name-IDs='*' --name-languages='*' --notdef-outline --output-file=Inter-SemiBold.min.otf
```

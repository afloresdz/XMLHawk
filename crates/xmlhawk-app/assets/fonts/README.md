# Tipografías / Typefaces

- `Inter-Regular.otf`, `Inter-SemiBold.otf`: [Inter](https://rsms.me/inter/) (SIL OFL 1.1, `LICENSE-inter.txt`).
- `JetBrainsMono-Regular.ttf`: [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (`LICENSE-jetbrains-mono.txt`).
- `lucide-subset.ttf`: iconos de [Lucide](https://lucide.dev/) (`LICENSE-lucide.txt`).

Inter y JetBrains Mono están modificadas para que el texto se maquete más
rápido; conservan todos sus caracteres. egui prepara el «shaping» de cada trozo
de texto con todas las reglas de la fuente, y las alternativas y ligaduras
opcionales (420 reglas en JetBrains Mono) multiplicaban por tres el tiempo de
maquetar texto:

- Inter conserva solo las funciones OpenType imprescindibles (`ccmp`, `locl`,
  `kern`, `mark`, `mkmk`).
- JetBrains Mono, la del editor, no lleva tablas de maquetación avanzada
  (GSUB, GPOS, GDEF): en una fuente monoespaciada no cambian nada salvo la
  colocación fina de los diacríticos combinados, que se ven en su posición por
  defecto.

Inter and JetBrains Mono are modified so that text is laid out faster; they
keep every character. egui prepares the shaping of every text run with all of a
font's rules, and the optional alternates and ligatures (420 rules in JetBrains
Mono) made text layout three times slower:

- Inter keeps only the essential OpenType features (`ccmp`, `locl`, `kern`,
  `mark`, `mkmk`).
- JetBrains Mono, the editor font, has no advanced layout tables (GSUB, GPOS,
  GDEF): in a monospaced font they change nothing but the fine placement of
  combining marks, which are shown at their default position.

Se generan con / Generated with [fontTools](https://github.com/fonttools/fonttools):

```bash
pyftsubset JetBrainsMono-Regular.ttf --unicodes='*' --layout-features='' --drop-tables+=GSUB,GPOS,GDEF --name-IDs='*' --name-languages='*' --notdef-outline --output-file=JetBrainsMono-Regular.min.ttf
pyftsubset Inter-Regular.otf --unicodes='*' --layout-features='ccmp,locl,kern,mark,mkmk' --name-IDs='*' --name-languages='*' --notdef-outline --output-file=Inter-Regular.min.otf
pyftsubset Inter-SemiBold.otf --unicodes='*' --layout-features='ccmp,locl,kern,mark,mkmk' --name-IDs='*' --name-languages='*' --notdef-outline --output-file=Inter-SemiBold.min.otf
```

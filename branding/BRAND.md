# XMLHawk — Sistema de identidad visual

**Structure without limits.** — *The open-source XML workbench.*

## Identidad

| Elemento | Definición |
|---|---|
| Marca | XMLHawk |
| Eslogan | Structure without limits. |
| Descriptor | The open-source XML workbench. |
| Valores | Libertad, precisión, eficiencia y transparencia |
| Personalidad | Profesional, técnica e independiente |
| Público | Desarrolladores, ingenieros e integradores |

El halcón simboliza la capacidad de inspeccionar estructuras complejas con
precisión. La X conecta con XML y el nodo geométrico representa la jerarquía
de los documentos.

## Color

| Nombre | Hex | Uso |
|---|---|---|
| Hawk Graphite | `#101820` | Fondo principal |
| Hawk Mint | `#46E0B8` | Identidad y acciones principales |
| Hawk Slate | `#2D4864` | Superficies y bordes |
| Hawk Cloud | `#F7FAFA` | Tema claro y texto oscuro |

Funcionales: éxito `#46E0B8`, información `#7DB5FF`, advertencia `#F6C768`,
error `#F87171`. En el tema claro, el verde de botones y texto es `#087F6D`
para mantener el contraste.

Los valores están en [`theme/tokens.css`](theme/tokens.css) y en
`crates/xmlhawk-app/src/theme.rs` (paletas oscura y clara de la aplicación).

## Tipografía

- **Inter** — interfaz, documentación, web y comunicación.
- **JetBrains Mono** — editor, ejemplos XML, rutas y mensajes técnicos.

## Lenguaje visual

- Ventanas y paneles rectos, con esquinas ligeramente redondeadas.
- Botones principales en verde menta con texto grafito.
- Iconografía lineal: [Lucide](https://lucide.dev).
- Pestañas activas marcadas con una línea menta.
- Bordes discretos en lugar de sombras.
- Modos claro y oscuro.
- Patrones inspirados en árboles XML, conexiones y nodos cuadrados.

## Comunicación

Inglés como idioma principal de la comunicación pública. Descripción para
GitHub: *The open-source XML workbench. Built for developers, designed for
freedom.*

## Archivos

```
branding/
├── logo/
│   ├── xmlhawk-logo-dark.svg / .png       símbolo + nombre, para fondos oscuros
│   ├── xmlhawk-logo-light.svg / .png      símbolo + nombre, para fondos claros
│   ├── xmlhawk-logo-tagline-dark.svg      con el eslogan, fondos oscuros
│   ├── xmlhawk-logo-tagline-light.svg     con el eslogan, fondos claros
│   └── xmlhawk-mark.svg                   solo el símbolo
├── icons/
│   ├── xmlhawk-icon.svg                   icono de aplicación (símbolo sobre Hawk Slate)
│   ├── xmlhawk-icon-small.svg             variante para 16–32 px
│   ├── xmlhawk-icon-256/512/1024.png
│   └── xmlhawk.ico                        16–256 px, el mismo que lleva el .exe
├── social/    xmlhawk-social.svg / .png    vista previa para redes y GitHub (1280×640)
├── theme/     tokens.css
└── BRAND.md
```

Los vectoriales están trazados a partir de las láminas de la guía de marca
(fondo transparente; colores exactos de la paleta). Cuando estén los archivos
exportados desde el diseño original, sustitúyelos con los mismos nombres: el
README, el icono del `.exe` (`crates/xmlhawk-app/assets/xmlhawk.ico`), el de la
ventana (`assets/xmlhawk.png`) y el símbolo de la barra de herramientas
(`assets/xmlhawk-mark.png`) se generan a partir de ellos.

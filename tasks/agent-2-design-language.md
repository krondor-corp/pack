# Agent 2: Design Language Rework

## Status: DONE

## What I did
Reworked the design language across all three frontends (Rust, Python, TypeScript).
Changed from blue-indigo / black-white to amber/yellow (#f59e0b) accent with dark-first, technical aesthetic.
Created a pixelated 3x3 grid "P" logo (inspired by jig.krondor.org).

## Design System
- **Accent color**: Amber/yellow `#f59e0b` (HSL: 38 92% 50%)
- **Logo**: 3x3 pixelated grid forming a "P" shape with opacity gradients
- **Dark-first**: Dark mode is the default experience
- **Typography**: Inter, -0.025em tracking on headings
- **Cards**: Subtle borders, hover:border-primary/30, no heavy shadows
- **Badges**: bg-primary/15 text-primary (translucent accent)
- **Footer**: Minimal single-row layout with logo + links + copyright
- **Header**: Border-bottom instead of shadow, compact navigation

## Files edited
### Rust (primary frontend)
- `rust/crates/app/static/style.css` — amber color tokens
- `rust/crates/app/static/icon.svg` — pixelated P logo
- `rust/crates/app/templates/layouts/base.html` — dark default, button fix
- `rust/crates/app/templates/layouts/home.html` — header/footer redesign
- `rust/crates/app/templates/layouts/app.html` — sidebar redesign
- `rust/crates/app/templates/pages/index.html` — landing page redesign

### Python (secondary)
- `py/apps/py-app/styles/main.css` — amber color tokens + gradient-text
- `py/apps/py-app/static/icon.svg` — pixelated P logo
- `py/apps/py-app/templates/layouts/base.html` — dark default, heading tracking
- `py/apps/py-app/templates/layouts/home.html` — header redesign
- `py/apps/py-app/templates/layouts/app.html` — sidebar redesign
- `py/apps/py-app/templates/pages/index.html` — landing page redesign
- `py/apps/py-app/templates/components/footer.html` — minimal footer

### TypeScript (secondary)
- `ts/apps/web/src/index.css` — amber color tokens + gradient-text
- `ts/apps/web/public/icon.svg` — pixelated P logo
- `ts/apps/web/src/components/hero.tsx` — centered hero, pack branding
- `ts/apps/web/src/components/header.tsx` — border-bottom header
- `ts/apps/web/src/components/features.tsx` — pack feature cards
- `ts/apps/web/src/components/footer.tsx` — minimal footer
- `ts/apps/web/src/components/about.tsx` — roadmap with pack features

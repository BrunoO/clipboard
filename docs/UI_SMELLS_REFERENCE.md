# UI Smell Reference

A working checklist for keeping CipherClipboard's UI restrained and functional. Adapted from the public-domain gist [“LLM UI Smells & How to Avoid Them”](https://gist.github.com/birep/bb865b2799d3f86d55fde62d7911afbb) by [birep](https://gist.github.com/birep). The original gist is intended as agent-facing guidance; this document summarizes the actionable rules for this repository and records our current guardrails.

## Core principle: the motivated move

Every visual choice should orient the user, communicate state, or reduce friction. If an accent, animation, gradient, badge, or label exists only because it looks nice, remove it. **If a design choice only announces that the creator knew how to make it, delete it.**

## The smells

1. **Monospace eyebrows / tactical furniture.** Tiny uppercase, tracked labels above headings (`// 02 — CONFIGURATION MODULE`, `STATUS: OPTIMAL`) when the heading alone is clear. Keep terminal-style labels only for genuine terminal output or state that needs them.
2. **Context leakage in copy and headers.** Telling the user about our stack or internal implementation (`SQLCipher`, `AES-256-CBC`, browser/backend mechanics) instead of what they can do and whether their data is safe. Audit strings through the user's eyes.
3. **Pulsing badges and fake telemetry.** Perpetual `ACTIVE` / `VERIFIED` / `SYNCED` pills or animated dots for normal states. Badges are for exceptional or changing state (`ERROR`, `SYNCING`, `Form 1/3`), never decoration.
4. **Generic purple / aurora monoculture.** Default indigo/violet accents, diagonal gradients, and blurry gradient blobs. Use high-contrast neutrals plus one deliberate accent token, and prefer flat fills over gradients.
5. **“Fingernail” cards and card inception.** Decorative tabs on card edges, or nesting bordered rounded cards inside cards to avoid using spacing and typography. Use whitespace, dividers, and type hierarchy; reserve cards for genuinely discrete items.
6. **Emoji and icon over-decoration.** Emoji prefixes on headings, navigation, and bullets. Use one consistent icon set only where the icon adds meaning; never use emoji as UI chrome.
7. **Performative marketing copy.** *Elevate, Unleash, Supercharge, Seamless, Experience the power…* Write literal, plain-spoken labels and hints. Don't repeat the button label in a sentence, and don't turn form instructions into slogans.
8. **The second-order “tasteful AI” trap.** Over-correcting from purple slop into a predictable cream-paper + editorial serif + terracotta/sage palette with decorative `//` marks. Match the design to the domain and existing platform conventions.

## Quick audit

| Check | Pass condition | Red flag |
| --- | --- | --- |
| Motivation | Every animation, border, gradient, and shadow communicates state or hierarchy. | “It looked too plain without it.” |
| Eyebrows | Uppercase/tactical labels only for real state or terminal output. | `01 // OVERVIEW — ACTIVE` above a heading. |
| Telemetry | Badges appear only for exceptional or changing states. | Pulsing green dot on an always-on state. |
| Leakage | User-facing copy describes the user's task and data safety, not our backend. | “Encrypted with SQLCipher AES-256-CBC” in the main chrome. |
| Copy voice | Direct nouns and verbs in the user's language. | *Elevate, Unleash, Supercharge, Seamless, Intuitive.* |
| Containers | Spacing and typography carry structure. | Card after card with little visual hierarchy. |
| Iconography | One consistent, functional icon set. | Emoji decorating headers, buttons, or nav. |

## How this applies to CipherClipboard

- **Icons:** Use the in-tree Material Symbols icon fonts in `src/icons.rs`; do not add emoji to UI strings.
- **Accents:** Functional selection, focus, and active controls use the live OS accent via `theme::accent_color`. Non-interactive brand marks use the single flat `theme::brand_accent_color` token; do not restore a multi-stop gradient.
- **Copy:** Keep technical implementation details (cipher names, keyring architecture) in diagnostics or tooltips, not in the main status bar or section subtitles.
- **Badges/pills:** Keep stateful pills (`SECRET`, `Form Mode`, `Next`, warnings, duplicate/format indicators). Item kinds should be expressed by content and quiet metadata where the content is already self-evident.
- **Motion:** The short copy-success pulse and toggle animation are state feedback and must respect the reduce-motion setting.

## Credit and license

Original taxonomy and phrasing: [birep, “LLM UI Smells & How to Avoid Them”](https://gist.github.com/birep/bb865b2799d3f86d55fde62d7911afbb), released into the public domain by its author (see the gist comments). This repository document is a condensed adaptation for CipherClipboard.

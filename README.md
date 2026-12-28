# Plunder

Plunder is an open-source desktop email client in development for macOS and Linux, with a focus on Omarchy. The design pairs a keyboard-driven inbox with a TypeScript plugin SDK.

This repository contains design mockups, an engineering plan and a runnable plugin simulator. The desktop client is still in planning.

- [Product decisions](DECISIONS.md) · [Engineering plan](PLAN.md) · [Release roadmap](REVIEW.md) · [Design guide](DESIGN.md)
- [Design system](https://claude.ai/artifact/U9t7PVUiVAQ3uMJrsQjbqR) · [Wireframes](https://claude.ai/artifact/5nTAzP31GyLUi8bBRptj6P) (private until shared; the design guide is the source)
- [Mac inbox](mockups/macos.png) · [Omarchy inbox](mockups/omarchy.png) · [Tiled reader](mockups/omarchy-tiled.png)
- [Plugin authoring guide](sdk/README.md) · [Follow-ups example](plugins/follow-ups/index.mts)

The original mockups show the earlier working name, KMail.

## Run the plugin tests

Use Node.js 24 or later. The simulator runs trusted local code with synthetic mail.

```sh
node sdk/plugin.test.mjs
```

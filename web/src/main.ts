/**
 * Freechan UI — entry module.
 *
 * The shell was 3,182 lines of boot + routing + handlers + rendering; the split
 * (cards 1-6) moved every concern into `web/src/app/*` and `web/src/v2/*`. What
 * is left here is the entry point and nothing else: the stylesheet import (so
 * Vite injects it before first paint) and the boot kick-off.
 *
 *   app/boot.ts     — load-time wiring, event listeners, route loaders, init
 *   app/render.ts   — the page shell and per-route content dispatch
 *   app/route.ts    — route parsing + post-ref resolution
 *   app/identity.ts — skeletonkey credential, claim surfaces
 *   app/compose.ts  — thread/reply forms, submit gates
 *   app/media.ts    — image attach/validate, bundle packing callout
 *   app/previews.ts — hover previews
 *   app/votes.ts    — post and author vote controls
 *   app/state.ts    — the shared store + appHooks
 *   app/dom.ts      — small DOM/format helpers
 *   v2/*            — protocol, connection, contract state, v2 markup
 */

import "./styles.css";
import { init } from "./app/boot";

init();

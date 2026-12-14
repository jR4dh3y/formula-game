# Manual livery integration

Use the existing GEN22 geometry and OriginalUV layout to show manually exported
PhotoCraft artwork for each entrant. Do not repaint textures during installation.

Constraints: Bevy owns rendering in `game/`; no changes to simulation rules or
`archive/`. Preserve unrelated menu and TODO edits. No commit or push requested.

| Surface | Applies | Evidence and check | State |
|---|---|---|---|
| CLI and Race setup | yes | Existing team/driver selection supplies session identities | Loader implemented |
| Player body and cockpit | yes | `CarSurface.entrant` selects an independent material instance | Unit and Vulkan fixture checks pass; artwork pending |
| Opponent near/far models | yes | Material names normalize `_lod` and numeric suffixes; original UVs retained | Path fallback and Vulkan fixture checks pass |
| Wheel covers | yes | `source_paint_front_covers` and `rear_covers` use the same lookup | Artwork pending |
| Tyres | yes | Existing compound lookup runs separately | Existing tests pass |
| Shadows | no texture change | Shadow proxies use unchanged geometry and opaque silhouettes | No material override needed |
| Other teams and legacy RB6 | yes | Missing files retain neutral paint; overrides restricted to GEN22 | Team isolation check passes |
| Restart and reverse selection | yes | Scene recreation reads new session identities; shared source materials stay unpainted | Instance isolation check passes; menu reversal not exercised |
| Multiplayer/network | no | Current checkout contains no online client; identities stay in presentation code | Not changed |
| Linux/Windows packages | yes | Builders copy installed livery directories | Source updated; packages not built |
| Documentation | yes | README describes exported filenames, driver overrides and LOD fallback | Updated |

The Vulkan `rendered_car_review` passed using isolated temporary driver textures
on the player and both opponent LODs. This verifies loading, not Ferrari appearance.

The referenced thread's PhotoCraft exports have not yet been located in this
session. Installation and verification with that specific Ferrari artwork remain
unfinished. Older generated artwork is not a substitute for those exports.

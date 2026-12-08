# Janus Demo Video Script & Remotion Spec (Launch Cut)

- **Rendered file:** `video/out/janus-demo.mp4` (`1920x1080`, `30 fps`, `H.264 yuv420p`)
- **Voiceover:** ElevenLabs `eleven_multilingual_v2` (George, continuous 6-scene Request Stitching + `/with-timestamps`, SSML `<break>` pauses, `VO_LEAD` transition clearance, `0.25s` trailing pad, normalized to `-16 LUFS`), spelled `Sol` and `janus dot shalom dot dev` for natural pronunciation.
- **Visual Direction:** Obsidian `#0A0A0E`, Janus Violet `#7C3AED`, Gallery White `#FAFAFC`, and Emerald `#10B981` alternating across directional curtain wipes, kinetic `Schibsted Grotesk` typography, interactive live browser captures (`janus.sshal0mm.dev`) with animated cursor clicks and zoom transitions, drawn SVG checkmarks, zero emojis, zero agent-terminal mention.

---

## 1. Spoken Script (Exact ElevenLabs Input)

1. **Scene 1 (`dark` -> full-bleed `violet` curtain):**
   > Every time you trade on Solana, anyone can watch your wallet. Your size. Your stops. Where your money goes. You shouldn't have to leave real markets just to stay private. This is Janus.
2. **Scene 2 (`white` gallery canvas):**
   > Pick a PIN and approve once in your wallet. Janus creates a private Shield right inside your browser. Nobody else holds your keys, and you never see another pop-up while you trade.
3. **Scene 3 (`dark` obsidian):**
   > Drop regular USDC in through Privacy Cash, and the trail back to your main wallet disappears. Need gas? One click swaps seventy-five cents into Sol with Jupiter Ultra. It works even when your Shield starts at zero Sol.
4. **Scene 4 (`white` gallery canvas):**
   > Now trade real Solana markets at full speed. One hundred and fifteen Phoenix perpetual markets, plus live prediction markets on World. We opened a five-x Sol long on Phoenix, closed it, and pulled our USDC straight back into the Shield. Then bought and sold a live World prediction.
5. **Scene 5 (`dark` -> full-bleed `emerald` flood):**
   > Try withdrawing back to your main wallet, and Janus catches the mistake before anything leaves. Cash out to a fresh address instead, then run the built-in privacy check. Grade A plus. Zero links.
6. **Scene 6 (`dark` obsidian -> monumental `Janus` & URL close):**
   > Twenty-nine real transactions, plus our on-chain Pinocchio guard, live on Solana mainnet today. Try the zero-dollar Judge Demo now at janus dot shalom dot dev. Janus. Trade without a trace.

---

## 2. Architecture (`video/src/`)

- `video/scripts/generate-voice.mjs` - Generates continuous 6-scene stitched `.mp3` clips with SSML `<break>` pauses via `/with-timestamps`, strips SSML tags in word alignment (`public/vo/words.json`), normalizes to `-16 LUFS` with `0.25s` trailing silence padding (`ffmpeg`), and stores padded durations (`public/vo/timing.json`) clearing scene transitions via `VO_LEAD`.
- `video/src/theme.ts` - `Schibsted Grotesk` + `JetBrains Mono` font loading via `@remotion/google-fonts`, color tokens, and easing helpers.
- `video/src/kit/` - Living backdrops (`backdrop.tsx`), directional curtain transitions (`transition.tsx`), kinetic text/grain/camera primitives (`fx.tsx`), SVG cursor/marks + word-synced film subtitles (`ui.tsx`).
- `video/src/scenes.tsx`, `video/src/JanusDemo.tsx`, `video/src/Root.tsx` - All 6 scenes wrapped in `<TransitionSeries>` with subtle camera push and ducked BGM.

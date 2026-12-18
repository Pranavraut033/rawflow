# Dramatic Look Presets — Research Notes

Summary of common tone-curve, split-toning, HSL, detail, and effect patterns behind bold photographic looks, synthesized in original notes for authoring rawflow schema-2 presets.

## 1. Teal & Orange Cinematic
- **Tone curve**: Lifted black floor (matte toe around `y = 0.06–0.10`) combined with a strong S-curve through shadows and highlights to preserve midtone punch.
- **Basic & HSL**: Pull highlights down, push contrast up; shift blues/aquas toward cyan/teal and boost their saturation; shift yellows toward orange and heavily desaturate greens (`-40` to `-70`) so foliage does not compete with the complementary palette; lift orange luminance slightly for skin separation.
- **Split toning**: Cyan/teal shadows (`185–205°`, sat `25–45`) paired with warm orange/amber highlights (`32–45°`, sat `25–40`), slight negative balance toward shadows.
- **Detail / Effects**: Moderate clarity (`+15` to `+25`), subtle grain (`15–25`), negative vignette (`-20` to `-35`).
- **Sources**:
  - https://fstoppers.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQG9wK8-4YJlo-CEHgI4AcvT7iL_AsE9uIwlG7K9Y0VbJjKsS7Iv9MGCKEUcfhYTwQHB2PajH0AYdNfHl3ok5RwZQ7oNG7pFD6bBEnhg5GPJtR0Xl5rBJ4ZfuReWZ5Tj6xBd6XlaWYF6mA7uQf9wrMU16owwR84l8QZsxSSQOA2phCtX6NCUdS7YXRo=)
  - https://tourboxtech.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQHr_anR8YFCWnvwgJcI3x1DGPSZUmd428CCwQq5Y6Wq9by-W--4VgxEQ1ODVKmMbjDWkA9Z9glSGK1M6mggpR3brc4NHSirme2F1Eo6BIRdPZotUqAzUyNmjSgeATbHOrFiccq3ln20iNfJRrjsKrCPDJG-eHJ_-vTthD5c)

## 2. Crushed-Black Faded Film
- **Tone curve**: Pronounced black-point lift (`[0, 0.10–0.14]`) with a flattened dark shadow shelf (crushed shadow detail before the lift) and gently rolled-off whites (`[1, 0.92–0.96]`), plus a midtone S-curve so subjects keep form.
- **Basic & HSL**: Slightly reduced global saturation; shift greens toward olive/yellow and mute blues/greens (`-30` to `-55`); keep reds/oranges warm.
- **Split toning**: Deep cyan/slate shadows (`200–225°`, sat `20–35`) with warm peach/amber highlights (`35–48°`, sat `15–25`).
- **Detail / Effects**: Strong fade (`25–40`) or curve lift, organic grain (`30–45`, size `1.4–2.0`), moderate negative vignette (`-25`).
- **Sources**:
  - https://presets.io (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQHJkUDJ0VGluDtIoqBl47cAvbxaqyqzi1k4ebzOU_t4SDzefaqR930fsRR7m9_lbwXQP0VyTrLmNS3WqTmTmRQk4DWW9tVu4VTjBft-7csMTOB_CR5He9iwND0NapVOYRqFlY1ooO0FHgR2mWoLRPyiONj0)
  - https://luttie.app (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQG8Dq3w1QzDKup9FR42rqBDROzaXy4rfxBLpduCYp1X3h-92lTyeDuC1EQXhLFy34XhwEOT-fWEm13-gDOk0vUxyFkzWi1DeyX9OBGrYvL53eHGc56a40cliw==)

## 3. High-Contrast Punchy Mono
- **Tone curve**: Steep S-curve crushing deep shadows (`[0.2, 0.08]`) and pushing upper midtones/highlights (`[0.78, 0.88]`), anchoring blacks at `0` for graphic inkiness.
- **Basic & HSL**: `monochrome: true`, high contrast (`+50` to `+75`), crushed blacks (`-35` to `-55`), boosted whites (`+25` to `+40`), darkened blue/aqua luminance (`-50` to `-75`) to turn skies near-black, lifted red/orange luminance (`+15` to `+30`) for skin/brick separation.
- **Detail / Effects**: High clarity (`+35` to `+55`), dehaze (`+15` to `+25`), gritty grain (`35–55`), strong vignette (`-30` to `-45`).
- **Sources**:
  - https://presetseditor.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQGGkr2GM5CHYvTPNnjTi1W0TY3lXYu9cPX4ZZPY1pkviGv5mYTCy-wwSpzUCzz_4XkAa14HpgOzhzuEZbuCM9tZ2m_2IWC0o_xMFrvxoPfrJHnJDTHX6txqY_sXFczOAebTP4Ffg2z5o9hlLuwfX946Gby8d_Uz0lLoDg==)
  - https://lifeafterphotoshop.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQFO97bxiz139p4r07mpPbrmXWfTRJnQ8YswMWvWQr-1dKakiJmt5X4t7UhAK0Gr7UKkPlFvPcjxyov3-xFRQWybpp8YTEvosYi5cJhVqtZXmoNQgsGAaGBJ6irDLLaTwvi6VQereNZwVMke84sDm9Q52w5fxLLMVKprL8NWwpAgwFc3dgdBLLYznQ==)

## 4. Matte Pastel
- **Tone curve**: High black-point lift (`[0, 0.14–0.18]`), soft rolled highlights (`[1, 0.93–0.96]`), gentle flat mid-section; slight blue lift in shadows and red bump in highlights via RGB channel curves.
- **Basic & HSL**: Positive exposure target (`+0.3` to `+0.5`), strongly negative contrast (`-30` to `-45`), lifted shadows (`+40` to `+60`), pulled highlights (`-40` to `-55`), shifted greens toward aqua/sage and heavily desaturated greens/blues (`-40` to `-65`), brightened orange/yellow/magenta luminance (`+20` to `+40`).
- **Split toning**: Soft dusty lavender/cyan shadows (`210–255°`, sat `18–30`) and warm peach/pink highlights (`30–50°` or `340°`, sat `20–30`).
- **Detail / Effects**: Negative clarity (`-25` to `-40`) for dreamy softness, fade (`25–40`), light grain (`15–20`).
- **Sources**:
  - https://presetpedia.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQEWd2eFIZG7N4DST1APD6Otvp5S4e7_crW3ylDF_jQvN5zchaj7y2enRZWuJmusBWr7KGbCpFc5EUTUTLkYpUuY2lfeql9li0PzhEAcy3Q7WLdKS-S3pPll485OMr68-YrQjvG_6P1e4hPcstg=)

## 5. Gritty Street
- **Tone curve**: Aggressive S-curve with deep shadow dip and crisp highlight shoulder, optionally a minimal black lift (`0.03`) to keep asphalt textured.
- **Basic & HSL**: Slight underexposure (`-0.25`), strong contrast (`+40` to `+55`), pulled highlights (`-40`), crushed blacks (`-30`), reduced global saturation (`-20` to `-35`) paired with selective vibrance or targeted red/amber retention; shift greens to dark desaturated olive (`s: -60, l: -30`) and darken blue luminance (`-35`).
- **Split toning**: Cold steel/teal shadows (`200–215°`, sat `25–35`) with muted dirty amber highlights (`40–48°`, sat `15–25`).
- **Detail / Effects**: Heavy clarity (`+45` to `+65`), dehaze (`+20` to `+30`), pronounced grain (`35–50`), strong vignette (`-35` to `-45`).
- **Sources**:
  - https://wolseleyfinearts.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQHwH8Y9iruxCkjj7hOIAeI4eYDqbAndl1n2SZvZSZDoVpXw_bwX__LHar6pim0TVkd7FJNfBxpIVXUJJv0QwM-zJVp7UkC-JHkw12aR1uPnYs-iDNqREmkW2khZ8bNa-aWdqxz7x-_fU155nga_eSxzXUmUAlCT_b2Dk5aL4M8V-Yu7mvI8w2fRGK5udMoXOiwbblPbl6vUoKYqscB73uPbpsSgv_TBWA==)
  - https://signatureedits.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQE91RdkAcrBVOsS9x8vdTqPPE6lA4fvvCPgH-iQ6RTziDKFeXaLd072tyI8rpCT3MhuknYiH2Br3afS9LCi-LfPQOULI5I8qxuxpGBBsyl65n31INe8mYVwQcakbzqTy_rl2sxAt63bgTHVg-R5h41pPZdB)

## 6. Neon Night
- **Tone curve**: Deep S-curve crushing murky darks while letting specular neon cores pop; blue/red channel cross-curves to reinforce electric cyan shadows and hot magenta highlights.
- **Basic & HSL**: Cool temp (`-20` to `-35`), magenta tint (`+15` to `+30`), high contrast (`+40` to `+55`), pulled highlights (`-45` to `-60`), crushed shadows/blacks (`-35` to `-50`); heavy HSL shifts—yellow hue `-80` & sat `-80` (strips sodium-vapor cast), green hue `-70` & sat `-70`, aqua/blue sat `+55` to `+75`, purple/magenta sat `+65` to `+80` and luminance `+20`.
- **Split toning**: Deep cyan shadows (`195–210°`, sat `45–60`) and electric magenta highlights (`315–335°`, sat `45–65`), negative balance (`-15`).
- **Detail / Effects**: Clarity (`+25` to `+35`), dehaze (`+20`), vignette (`-35`), light-moderate grain (`20`).
- **Sources**:
  - https://cinemorapresets.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQE3EYLIi0uz6iH46QSf2l42mppcsUuRZUwuZvpxZRVp1_6CZSjTgNP6YLPIqNWKbijnx_DUKs1UCLtXwPqmj7df260yQt0ljciiLnmdcbl4K61gzDWUMMQ6YxvDiMHpQ6S1XEI6ZJe6dtRQTBSp)
  - https://photoshoptrainingchannel.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQHCD0jzxDOt2mfasm7yEjo5MQ8AsyPjrd32CHRCJg4QbBmTyxGk3cKBceYC_VPF5UzPxNSMQyxiRJdISg7dU7Cpf3Z6Vt7aapZRf5PIMpdiwgwdhT_i2aKG_Ck-JluRBhGu24xznypCim_nhpUyK0eSPXP3a5FQN4KDpvv2pqn9NpChiw==)

## 7. Golden-Hour Glow
- **Tone curve**: Warm lifted mid-highlights, gently lifted black floor (`[0, 0.05]`), boosted red channel mid-highlights and slightly lowered blue channel highlights for sun-drenched warmth.
- **Basic & HSL**: Warm temp (`+35` to `+55`), slight magenta tint (`+10` to `+18`), moderate contrast (`+15`), pulled highlights (`-35`), lifted shadows (`+25`), vibrance (`+35`); push yellows toward amber/orange (`h: -25, s: +45, l: +20`), boost orange sat/lum (`s: +35, l: +20`), shift greens toward warm olive (`h: -40, s: -25`), soften blues (`s: -30`).
- **Split toning**: Rich golden/amber highlights (`38–48°`, sat `45–60`) with warm bronze or soft violet-blue shadows (`25–35°` or `235°`, sat `15–25`), positive balance (`+25`).
- **Detail / Effects**: Negative clarity (`-20` to `-30`) for halation/bloom, subtle vignette (`-20`), fine grain (`15`).
- **Sources**:
  - https://cinemorapresets.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQG70YTSXZ8cwmVoiA05Auh5iIpKHigAjZCJKc7F32J3aILAj4HuFFw_CFy_nD405vF_k8Hj7TAYfWfHghOmrsO1d7rScFCmHqKLfalv7x_mPgp_Y9qpjvTMPrKv4aYOMOgzhy_Iyu4uJCp2V2u6np4=)

## 8. Cold Desaturated Thriller
- **Tone curve**: Firm S-curve with slightly lifted charcoal blacks (`[0, 0.06]`) and capped whites (`[1, 0.92]`); lifted blue midtones and suppressed red highlights for a clinical steel cast.
- **Basic & HSL**: Cold temp (`-35` to `-50`), slight green tint (`-10` to `-18`), underexposed (`-0.35`), high contrast (`+40` to `+55`), heavily pulled highlights (`-55` to `-70`), deep shadows (`-30`), strong global desaturation (`-45` to `-60`); drain yellows (`-65`) and greens (`-55`), preserve cool blues (`+15`).
- **Split toning**: Steel cyan-blue shadows (`200–215°`, sat `35–50`) and pale ice-blue/greenish highlights (`190–210°`, sat `15–25`).
- **Detail / Effects**: Clarity (`+30` to `+45`), dehaze (`+20`), strong vignette (`-40`), fine gritty grain (`25–35`).
- **Sources**:
  - https://picturecorrect.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQG3mdkXPGbNKqwo0_4Ro8ILcFjXBO-DQt_1gGgm47_oyGir3lkxN2f56gGwKAAtXO4elFCE09fCYCiM_FBS6hDUwMcXyZjgTDDo1d7flYjdxJoIMoQV3jFlL4RTI1zVJlkAV9nG9xl1t9hMi2j5NCpc1xh7w2_NQz9ANTvx77fj0dIY1QDtUVVfOpy0PufTTMRhLKFU)
  - https://lookbase.app (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQF1WEPIBYsreg-B0yPY6pOQWTBiJ8AfBGewf0iKCMJ6LLxi3ntsuCRdLhwqBUalyH7QaaLlGZyspwClPw36aBA-MSfvr9TuqU3pwUfRD4s7PnIq7vJpmUu58j8bKx9h)

## 9. Vivid Landscape Pop
- **Tone curve**: Crisp S-curve anchoring blacks at `0` and whites at `1` to maximize dynamic punch across skies and foregrounds.
- **Basic & HSL**: Contrast (`+35` to `+50`), highlights (`-45`), shadows (`+35`), whites (`+25`), blacks (`-25`), strong vibrance (`+50` to `+70`) and saturation (`+25` to `+35`); darken blue luminance (`-35` to `-50`) and boost blue/aqua saturation (`+45` to `+60`) for dramatic skies, enrich emerald greens (`h: +15, s: +40, l: -15`) and warm earth reds/oranges (`s: +35`).
- **Detail / Effects**: Clarity (`+35` to `+50`), dehaze (`+30` to `+45`), sharpen (`amount: 40`), subtle vignette (`-20`).
- **Sources**:
  - https://fstoppers.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQGEQfN1qGTx8mDyRVrg_z0luTTg6gXK_TRBUHPeLdmFmTx8YH1efNZoN22H1q-ZVZewr5vlPAag0Tk50aLEpIWyo43QCeUlpreLXLtvrddP_VcRUQB8o208tAjF1oMzVzBGoGMFQMLD0YgQvfiUDcaUZT70vQdoFceMIuY2Hh_wquKB763lhpxZ)

## 10. Split-Tone Dusk
- **Tone curve**: Deep twilight S-curve with slightly lifted indigo-tinted blacks (`[0, 0.05]`) and compressed bright highlights.
- **Basic & HSL**: Cool-leaning temp (`-15`), magenta tint (`+15`), contrast (`+30`), highlights (`-45`), shadows (`-20`), vibrance (`+25`); shift blues toward deep indigo/violet (`h: +20, s: +40, l: -25`), boost purple/magenta (`s: +45`), push oranges/reds warmer (`s: +35`) for horizon glow, mute greens (`s: -45`).
- **Split toning**: Deep indigo/cobalt shadows (`225–245°`, sat `45–60`) paired with glowing coral/magenta-amber highlights (`340–25°` or `20–35°`, sat `40–55`), neutral-to-warm balance.
- **Detail / Effects**: Clarity (`+20`), dehaze (`+20`), vignette (`-30`), light grain (`15`).
- **Sources**:
  - https://jacquesjulien.com (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQEj4y8moBm-bjk2YpEwGE_HN-oAes3_RT3JVbG51vGyVED8Ks87zMXvanuul6A_sJQ8TpQRqsN6UgTgp0Lo0JrSaNmpxqBMzLC9dRkploonbA7215BGC4wESFw_BIweM9oiK4aCp4NrlVFXoA==)

## 11. Harsh Bleach (Extreme Silver-Retention Bypass)
- **Tone curve**: Steep, aggressive S-curve crushing shadows hard (`[0.25, 0.10]`) and driving upper tones metallic bright (`[0.75, 0.90]`), with slight cool blue shadow/highlight separation.
- **Basic & HSL**: Very high contrast (`+65` to `+80`), highlights (`-35`), shadows (`-45`), whites (`+35`), blacks (`-40`), severe global desaturation (`-65` to `-78`); mute greens/yellows (`-70`) and reds/oranges (`-40`) so only a ghostly metallic trace of color survives.
- **Split toning**: Cold silver-teal shadows (`195–205°`, sat `25–35`) and stark cool-steel highlights (`210–220°`, sat `10–20`).
- **Detail / Effects**: High clarity (`+45` to `+60`), dehaze (`+25`), heavy biting grain (`45–60`, size `1.6`), strong vignette (`-35`).
- **Sources**:
  - https://luttie.app (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQFIWAtR4T1m65NV5j6qz_99hVdo6nYWI0DF4vzMy39om5cFMG6Jfud4IF3JFvhNei16XgBty4aCO8BoVmFZwlg6t4YsjysnaV6aVwB0RBdp1D2a1vxGEtALPEUu)
  - https://vinc.ai (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQGHxkO-luywwFmp8OdgHf2rZ9go77Hv8XtGNybYQ8pHFsZFrRbd5noeuUI0gHpfhtDACHxXAhPEPrvMpKibQaZw5Jw_vDP4I_mD-VsvJD26JW2mjRRF8UsXtFN8OZ08_rk=)

## 12. Infrared-Style Mono
- **Tone curve**: High-contrast S-curve with luminous upper midtones/highlights (`[0.72, 0.88]`) and deep darks (`[0.22, 0.10]`) to accentuate the surreal Wood Effect contrast between glowing foliage and pitch-dark skies.
- **Basic & HSL**: `monochrome: true`, high contrast (`+50` to `+65`), whites (`+30`), blacks (`-30`); extreme HSL luminance shifts prior to mono conversion—`yellow.l: +80`, `green.l: +80` (turns foliage stark white), `blue.l: -80`, `aqua.l: -70` (turns skies near-black), `orange.l: +25`, `red.l: +20` (keeps skin smooth/bright).
- **Detail / Effects**: Moderate negative clarity (`-10` to `-15`) or subtle positive clarity with soft glow, dehaze (`+20`), fine grain (`25`), moderate vignette (`-25`).
- **Sources**:
  - https://presetlab.live (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQG1a4ULLqVDzER-slGpu7R945KZnNMDrjXqfp6ssg2RcgyA6selrzAV1_8luJFkK8bmfeJvZNho4kszJnW9N-A6AbNahroYsN953GwNWIWd29NbOMYtyJDNJ-JG3I1DCg==)
  - https://luttie.app (search redirect: https://vertexaisearch.cloud.google.com/grounding-api-redirect/AUZIYQFIWAtR4T1m65NV5j6qz_99hVdo6nYWI0DF4vzMy39om5cFMG6Jfud4IF3JFvhNei16XgBty4aCO8BoVmFZwlg6t4YsjysnaV6aVwB0RBdp1D2a1vxGEtALPEUu)

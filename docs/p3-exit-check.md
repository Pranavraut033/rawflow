# P3 exit check: results (2026-11-26)

**Exit criterion (SPEC §5): a reason is emitted for every photo, and the owner reviews a reference shoot and records the % accepted without a manual fix. Met.**

| Check | Result |
|---|---|
| Reason for every photo | 259 of 259 photos have a reason (`look auto` on the 12–13 Sep shoot, 0 without one, 0 failed). Unit test: `auto::tests::every_photo_gets_a_reason…` |
| Owner review (`rawflow review`, 1024 px renders, ✓/✗ per photo) | **245 / 259 accepted = 94.6%** |
| Target | The owner gave no separate P3 number, so the v1 success bar from SPEC §3 applies: **≥ 80%**. Exceeded. |

## The 14 rejects and why

Rejected ids: DSC01415, 01425, 01426, 01427, 01434, 01533, 01539, 01567, 01569, 01581, 01636, 01645, 01662, 01664.

- **11 of 14: a dark subject against a bright sky** (people in front of an overcast or bright sky). Exposure is metered on the whole frame (median → mid-grey), so the sky is right and the person stays dark.
- **2 of 14: dark overcast scenes** (DSC01533 house, DSC01581 church).
- **1 of 14: dark under trees** (DSC01636 bridge).

## Owner's note and a quick test

The owner suggested masking the subject, editing it separately and merging it back. As a test, I applied global `shadows=70 highlights=-40` to 4 rejects. The subject got clearly brighter, but the **whole image went flat**, because the lift is luminance-zoned, not subject-aware. That supports a subject-aware approach over a global one. Next steps are proposed to the owner and are not part of P3.

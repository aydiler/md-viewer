# Asset reference

Wide tables wrap their text and re-fit when the window or a sidebar changes size.

| Field | Description | Allowed types | Required | Platforms |
| --- | --- | --- | --- | --- |
| `id` | Stable identifier used by the loader when resolving references across packs | string, uint64 | Required | all |
| `lod` | Level-of-detail bias applied before sampling; negative values sharpen the result | float | Optional | desktop, console |
| `flags` | Bit field controlling streaming, residency and eviction behaviour at runtime | uint32 | Optional | all |
| `budget` | Upper bound on resident bytes for this pack, enforced by the eviction pass | uint32 | Optional | console |

## Small tables stretch too

| Key | Value |
| --- | --- |
| format | glTF 2.0 |
| compression | zstd |

Drag a divider to make a column wider.

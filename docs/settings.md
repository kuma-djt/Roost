# The settings file

One file is the whole of what a person chose. The questions write it, it can be edited by hand, and copied to another node it gives the same view of the same feeds. Every writer's file passes the same check (`parse` in [src/settings.rs](../src/settings.rs)).

```json
{
  "roost": 1,
  "show": ["adsb", "ais"],
  "center": { "lat_deg": 10.0, "lon_deg": -30.0 },
  "range_km": 20,
  "fade_after_s": 120
}
```

| Key | Allowed | Meaning |
|---|---|---|
| `roost` | `1` | The version of this format |
| `show` | `"all"`, or a list of Pidgin `source.system` names | Which feeds to draw |
| `center` | `"middle"`, a position, or `{"follow": "<entity_id>"}` | The middle of the map, which range and bearing are measured from: the middle of the tracks (moved in steps, so the map holds still under them), this node, or one track. Range, bearing and rings are shown only for the last two |
| `range_km` | `"fit"`, or 1 to 500 | How far out to show. `"fit"` goes up in round steps and holds every track that has not faded, or all of them once nothing is heard |
| `fade_after_s` | 10 to 3600, whole | How long after its last position a track fades, and how long a detection stays |

## Rules

1. Every key is required. A missing key, an unknown key or a value that is not allowed is refused, and the refusal names the key and what it must be.
2. Refused settings change nothing: the view and the file stay as they were.
3. A file refused when Roost starts is left as it is, and the page says what is wrong with it. It is replaced only when a person presses Show my view.
4. A feed in `show` that is not being heard stays in the file, and the page says it is not heard.
5. A new file is written whole beside the old one, then swapped in.

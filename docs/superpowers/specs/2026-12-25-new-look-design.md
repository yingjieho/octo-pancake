# OctoPancake: a new look

**Status:** built on 2026-12-25, then partly replaced the same day. The current screens, words and dark mode are in `docs/wireframe/README.md`. Still true here: the choice of the logo's world, the octopus moods and the rules marked below.

**Why:** the user loves the logo, but finds neither light nor dark mode appealing yet and asked for a new layout and styling with a real "wow".

**Goals**
- The first screen makes people smile and shows at once what the app does.
- Light and dark mode are each designed on purpose, not the same screen recoloured.
- Someone new can start a test without reading instructions.

**Non-goals:** new load testing features, engine changes, a new logo, new export formats.
**Must never:** make text hard to read, slow down or distort a running test, load anything from the internet, or weaken the safety rules in `AGENTS.md`.

## Approaches
1. **The logo's world (chosen):** the octopus on its pancakes floats in the sea, and the whole app takes its colours and shapes from that scene. The most memorable option, and it builds on what the user already loves. More drawing to look after.
2. **Polished dashboard:** keep the sidebar and panels, improve colours and spacing. Least work, but close to the look the user turned down twice.
3. **Glass and glow:** dark gradients, blur and neon. Striking at first, but common, harder to read, and unrelated to the logo.

## Design (first version; layout, words and dark mode since replaced)

### Two moods
| | Light: sunny morning | Dark: sunset |
|---|---|---|
| Sky | bright blue to peach | indigo to violet, coral only near the horizon |
| Light source | yellow sun | cream moon and stars |
| Page | pale sky blue | soft indigo, never near-black |

Butter, aqua, coral, periwinkle and mint are the same in both modes and always carry navy text. Headings, buttons and big numbers use Fredoka, a rounded open font kept inside the app. Everything else uses the system font.

### Layout
The sidebar goes. A top bar holds the logo, Home, Tests, History and the light/dark button, plus Running during a test.

```
Home                                       Test editor
+--------------------------------------+   +--------------------------------------+
| logo     Home Tests History     mode |   | logo     Home Tests History     mode |
| How much can              (sun)      |   | Test name             Delete Try once|
| your site take?          octopus     |   | +- What visitors do -+ +- Crowd ---+ |
| [ web address ][Start]   pancakes    |   | | 1 Sign in          | |  20 users | |
| Gentle  Busy  Rush     ~~~ sea ~~~   |   | | 2 See the menu     | |  o o o .  | |
| Your tests: [card] [card] [+ new]    |   | | 3 Check out        | |  [Start]  | |
| Latest results                       |   | +--------------------+ +-----------+ |
+--------------------------------------+   +--------------------------------------+

Result
+--------------------------------------+
| (octopus in ring)  Passed            |
|                    It met both goals |
| [per second][95% within][avg][errors]|
| [ requests chart ][ response chart ] |
| goals, steps, status codes, errors   |
+--------------------------------------+
```

- **Home:** headline, address box, three sizes, then test cards and the latest results. Cards fill the row, so there is no empty right half.
- **Test card:** size and length on a coloured top with the shape of the load, last result below, and a play button.
- **Tests:** every saved test as a card. **History:** a table with a small octopus showing how each run went.
- **Editor:** numbered steps on the left. On the right, a crowd card with a big number, a slider, and 100 dots worth 5 users each.
- **Confirm box:** still names each remote site and puts the cursor on Cancel first.

### The octopus reacts (still true)
| Mood | When |
|---|---|
| Worried | a finished run made no requests |
| Dizzy | more than 10% of requests fail |
| Cheering | all goals passed, even with a few errors |
| Worried | more than 1% fail, or a goal is missed |
| Happy | anything else, including a healthy test in progress |

The first matching row wins. The result heading always says the same in words, so the face is never the only signal. A stopped run is never shown as passed or failed.

### Rules (still true)
- Text contrast is at least 4.5:1, or 3:1 for headings of 24 px and larger. This includes text over the sky.
- The Error rate tile turns red when there are errors and the octopus is worried or dizzy, otherwise it stays plain. A passed run must not look alarming.
- The top bar is always solid.
- Background movement pauses while a test runs, because the drawing and the engine share the same computer. It is off when the system asks for reduced motion.
- Run is visible at the top of the editor without scrolling.
- Redrawing the page never interrupts typing or loses the keyboard position.
- Everything works by keyboard with a visible outline, and fits without sideways scrolling at 900 x 620.
- The HTML report has the same look and opens offline as one file.
- The security policy gains only `font-src 'self'`.

## Problems found in the draft, all fixed
| Problem | Cause |
|---|---|
| Headings and numbers look thin | the downloaded font has one weight only |
| Octopus looks faded in the ring | the ring is drawn over it |
| White text over the coral sunset is hard to read (2:1) | text sits on the bright end of the gradient |
| Page text shows through the top bar | the bar is see-through |
| Menu text vanishes for a moment on a switch | background fades, text colour doesn't |
| Errors tile is coral on a passed run | it reacts to a single error |
| Gap under the load shape on cards; a star behind the headline | sizing and position |

## Done when
- Tests and lint pass, including a new contrast test for both modes.
- Every screen has been looked at in both modes at 1280 x 860 and 900 x 620.
- The real app has run the practice shop from start to result, and the user has seen it and likes it.

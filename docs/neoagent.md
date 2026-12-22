# NeoAgent

NeoAgent turns a wish about your photo into things you can look at and move. It is not a chat: what comes
back is looks on your own picture to choose from, controls made for what you asked, and changes shown one
by one.

![NeoAgent's three directions for a photo of a hornbill, large in the window, each with one line that says why](images/neoagent-directions.jpg)

## Connecting it

It thinks with an AI service of your choice, through **your own key**. Open the NeoAgent view (Ctrl+J), pick
the service, press *Get a Key…*, and paste the key into NeoSet.

| Service | What it costs |
|---|---|
| **Claude** (Anthropic) | Paid by use, from credit you add to your own account. |
| **Gemini** (Google) | There is a free key with a daily allowance, and a paid one. |
| **Other** | Any service or company server that speaks the common “chat completions” language and has a model that can see pictures and call functions. |

NeoSet recommends the best model your key can use; the settings list all of them, each with a rough price for
three directions where the price is known. What you have spent this month is shown there too, and you can set
a monthly limit at which NeoAgent stops. The amounts are NeoSet's own estimates from public prices; the
service's bill is what counts.

## What to do with it

- **Three directions** (Ctrl+Shift+J). It reads the photo and makes three quite different looks for it. They
  show large on your picture; point at one to see it in full, press 1, 2 or 3 or click to take it. The look is
  then built in front of you, block by block, and is an ordinary look afterwards.
- **Say a wish**: “make it feel like late summer”. You get controls made for those words, such as *Sun warmth*
  and *Haze*, a pad that moves two of them at once, and a few named places in between.
- **At a block**: the star beside every block opens a small window right there. *Softer*, *Bolder*, *Three
  Alternatives*, or your own words, about that block alone.
- **Show a picture** whose colors, light and mood you like, and let it work towards that.
- **When a wish can mean two things** it shows both on your photo and lets you pick.

Every change is a card: what moved, by how much and why, how the picture was before, an *amount* to keep only
part of it, and an *Undo* of its own that takes this one change back and leaves everything you did since.
Each is also one step on the timeline, like anything done by hand.

It speaks up by itself only if you switch *Suggest things by itself* on.

![A wish turned into controls: the look in the picture, and beside it a card with sliders named after the wish](images/neoagent-wish.jpg)

## What it sees, and where that goes

- **Your key** is kept in the computer's own password store (Keychain, Credential Manager, Secret Service), or
  only until you close NeoSet if you prefer. It is sent to the service it belongs to and nobody else, and is
  never written into projects, presets or settings.
- **Your photo** is sent only after you allow it, once for each photo or always. The service gets a small copy
  (at most 1024 pixels wide or high), without the file's name, place or other details. If you say no, NeoAgent works from
  measurements such as light, contrast and colors.
- **Your words, the look's settings and the library's names** go with each request. NeoSet has no server in
  between.
- **The model** cannot open files, run programs or reach the network. It can only ask NeoSet to try, show or
  make edits of a look, and NeoSet checks each one.
- **What it learned about your taste** (what you chose and what you took back) is kept on this computer, can be
  read and deleted in the settings, and is part of later requests.

What the service does with a request is up to its own terms. Two things worth knowing (December 2026): with a
*free* Gemini key, Google may use what you send to improve its products, and people may look at it; with a paid key it
does not. Anthropic keeps requests to Claude Opus 5.6, the model NeoSet recommends, for 30 days. NeoSet asks Gemini not to store
conversations.

## How it is made

`crates/neoagent` holds everything but the interface:

- `session`: one conversation about one photo. A request goes in, one *card* comes out: options (directions,
  alternatives, a question), a change, or an answer. The model works by calling seven tools: look blocks up, try
  and measure drafts in private, show them, change the look, answer.
- `change`: the small language the model writes edits in. Everything is checked against the library, with errors
  that say what would be right, so the model can correct itself. Edits are made on a copy with the same commands
  a person's clicks use.
- `measure`: what a render looks like, in numbers: light, contrast, color, detail, and how much changed. The model
  gets these with each draft, and for every block how much of the picture it changes and which way. The drafts are
  compared, so three directions are three different ones.
- `panel`: controls made for a wish, as ordinary macros of the look. A control that would hardly move the picture is
  sent back.
- `connect`: the services. Claude through Anthropic's own Rust library, Gemini through Google's Interactions
  API, everything else through chat completions. If Claude declines a request, the service may answer it with another
  Claude model.
- `cost`: public prices, the month's sum and the limit.

NeoSet also keeps an eye on how the model works. It shows the model what the app takes the photo's subject to be, so
that a wrong outline is noticed, and nothing is shown or applied before the model has seen the picture of it.

A change arrives in the look as one command, `neoset.look.replace`. Undoing it later is a three-way merge
(`neodag::merge`): the look before the change, the look after it, and the look now.

`cargo run -p neoset-studio --example neoagent -- FOLDER` clicks through all of it with a scripted model in
the place of a real one, and saves pictures. `crates/neoagent/tests` and `apps/neoset-studio/tests/neoagent.rs`
work the same way; none of them needs a key.

# Player commands

Every player can use these built-in commands. Type a command at the prompt
and press enter. Commands match on a prefix, so `n` is enough for `north` and
`inv` for `inventory`, as long as the prefix is unambiguous.

## Looking around

| Command | Aliases | What it does |
|---|---|---|
| `look` | `l` | Show the current room: title, description, obvious exits, the players here, and anything else here. |

## Seeing other players

`look` lists the players in your room on their own line: `Alice is here.`,
or `Alice, Bob and Carol are here.` when several are present. Objects are
listed separately under "Also here:".

When a player logs in you see `Alice appears from nowhere.`, and when they
quit or lose their connection you see `Alice disappears.`. Walking between
rooms is announced as well (`Alice leaves north.` / `Alice arrives from
south.`).

## Moving

| Command | Aliases | What it does |
|---|---|---|
| `north` | `n` | Leave through the north exit. |
| `east` | `e` | Leave through the east exit. |
| `south` | `s` | Leave through the south exit. |
| `west` | `w` | Leave through the west exit. |
| `up` | `u` | Leave through the up exit. |
| `down` | `d` | Leave through the down exit. |

Moving shows you the room you arrive in. If there is no exit that way, the
game tells you so and you stay put. Players in the room you leave see you
depart, and players in the room you enter see you arrive.

## Talking

| Command | What it does |
|---|---|
| `say <message>` | Speak aloud. |

Everyone else in your room hears what you say. A message can be at most
4 KiB. The game strips any terminal control codes you type and shows color
markup literally, so you cannot inject styling or escape sequences into what
others see.

## Who's around and leaving

| Command | What it does |
|---|---|
| `who` | List the players currently online. |
| `quit` | Leave the game and disconnect. |

## Items

| Command | Aliases | What it does |
|---|---|---|
| `get <object>` | `take` | Pick an item up off the floor. |
| `drop <object>` | | Put an item you are carrying down. |
| `inventory` | `i`, `inv` | List what you are carrying. |

### Picking the right object

When more than one nearby object matches what you typed, you can say which
one you mean:

- By number: `get sword.2` takes the second matching sword.
- All of them: `get all coin` takes every matching coin.
- Otherwise the game lists the matches with numbers and asks which you meant.
  Type the command again, more specifically. The game does not wait for an
  answer.

Object names match on a prefix and ignore case, so `get gob` finds the goblin's
loot bag if `gob` is unambiguous.

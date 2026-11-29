# Getting started

This page covers what happens between connecting and standing in the world.

## Connecting

When you connect, the game shows a welcome banner (each server sets its own
wording) followed by a prompt telling you how to log in or register. At this
prompt you can use these commands:

| Command | What it does |
|---|---|
| `login <name>` | Log in to an existing account. |
| `register <name>` | Create a new account. |
| `who` | List connected players. *(Currently a stub that always returns an empty list.)* |
| `help` / `?` | List the commands available at this prompt. |
| `quit` | Disconnect. |

## Logging in

Type `login <name>`. The game asks for your password:

```
> login aria
Password:
```

Type your password and press enter. If the name or password is wrong, you
get a generic "login failed" message. The game does not say whether the name
exists, so failed logins cannot be used to discover valid account names.

Each address gets 5 login or registration attempts per minute. Past that,
the game answers "Too many login attempts. Try again later." without
checking the password. Wait a minute and try again.

!!! note
    The server asks your client to stop echoing while you type a password
    (telnet echo suppression, RFC 857). Most MUD clients and plain `telnet`
    honor it. If yours does not, the password shows on screen as you type,
    so watch who can see your screen.

## Registering

Type `register <name>` to create a new account. Names may use letters,
digits, and `_ ' -`, must be between 1 and 32 characters, and cannot
consist entirely of digits. The game asks for the password twice to catch
typos:

```
> register aria
Password:
Confirm password:
```

If the two entries don't match, you go back to the connection prompt; type
`register <name>` again to retry. If the name is already taken, the game
tells you, and you can pick another the same way.

## Choosing your character

After you log in or register, you pick which character to play:

```
Your characters:
  1) aria
  2) borin
Type 'play <name or number>' or 'new <name>'.
```

| Command | What it does |
|---|---|
| `play <name>` | Enter the world as an existing character, by name. |
| `play <number>` | Enter the world as an existing character, by its position in your character list. |
| `new <name>` | Create a new character and enter the world as it. |

A new account has no characters, so the game prompts it straight to
`new <name>`. Character names follow the same rules as account names
(letters, digits, `_ ' -`, 1–32 characters, not all digits).

Once you are in the world, see [Player commands](commands.md) for what you
can do.

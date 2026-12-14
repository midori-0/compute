# Links Handheld Programmers to this computer through Link Cards.
#
#   link                 whether linking is on, and how many cards are linked
#   link on, link off    whether Shift+right-clicking this computer with a card links it
#   link list            the ID of every linked card
#   link remove <id>     unlinks a card, which then can't reach this computer
#
# The links are kept by Minecraft, with the world. Turning linking off doesn't remove the
# links already made.
import host
import screen

USAGE = "Commands are link on, link off, link list and link remove <id>"
RED = 0xFF5555


def error(message):
    screen.set_text_color(RED)
    print(message)
    screen.set_text_color(0xFFFFFF)


def count(n):
    if n == 0:
        return "No Link Cards are linked."
    if n == 1:
        return "1 Link Card is linked."
    return str(n) + " Link Cards are linked."


def main(args):
    on, cards = host.call("link.state")
    if not args:
        print("Linking is " + ("on" if on else "off") + ". " + count(len(cards)))
        print(USAGE)
    elif args == ["on"]:
        host.call("link.set", True)
        print("Linking is on. Shift+right-click this computer with a Link Card to link it.")
        print("Type 'link off' to turn it off again.")
    elif args == ["off"]:
        host.call("link.set", False)
        print("Linking is off. Linked cards still work. 'link remove <id>' removes one.")
    elif args == ["list"]:
        if not cards:
            print(count(0))
        for card in cards:
            print(str(card))
    elif args[0] == "remove":
        card = None
        if len(args) == 2:
            try:
                card = int(args[1])
            except ValueError:
                pass
        if card is None:
            error("Give an ID from 'link list', such as 'link remove 7'")
        elif host.call("link.remove", card):
            print("Removed Link Card " + str(card) + ". It can no longer reach this computer.")
        else:
            error("No Link Card " + str(card) + " is linked to this computer.")
    else:
        error(USAGE)


main(argv[1:])

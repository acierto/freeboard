De schijf van deze {os}-computer raakt vol: {free} vrij van {total}. Breng de vrije ruimte naar {target} door dingen te verwijderen die ik terug kan krijgen of niet nodig heb. Dat getal is de vrije ruimte waarmee je eindigt, niet de hoeveelheid die je verwijdert.

Goede plekken om te kijken:
- Docker: gestopte containers, ongebruikte images zonder tag, buildcache (eerst docker system df; verwijder nooit volumes)
- Pakketcaches: npm, pnpm, yarn, pip, Homebrew, Cargo, Gradle, CocoaPods
- Xcode DerivedData, oude simulators, iOS DeviceSupport
- node_modules, target/, .venv in projecten die 30+ dagen niet zijn aangeraakt
- git-worktrees zonder niet-gecommitte wijzigingen en zonder ongepushte commits (behoud de branches)
- Lokale AI-modellen die ik 30 dagen niet heb gebruikt (Ollama, LM Studio, Hugging Face-cache)

Kom nooit aan: {protected}
Verwijder nooit iets met niet-gecommitte git-wijzigingen. Leeg nooit de prullenbak. Gebruik nooit sudo. Weet je niet zeker of iets te herstellen is, laat het dan staan en noem het.

Grootste mappen op dit moment:
{disk_snapshot}

Werk de lijst af en begin met wat het veiligst en grootst is. Controleer na elke verwijdering de vrije ruimte met een commando en print één regel in precies deze vorm, met docker, xcode, models, caches, projects of other als laatste woord:
FREED 4.2 GB docker
Stop zodra de vrije ruimte {target} bereikt en vat dan samen wat je hebt verwijderd.

Die Festplatte dieses {os}-Computers wird voll: {free} frei von {total}. Bring den freien Speicher auf {target}, indem du Dinge entfernst, die ich wiederbekommen kann oder nicht brauche. Diese Zahl ist der freie Speicher am Ende, nicht die Menge, die du löschst.

Gute Stellen zum Suchen:
- Docker: gestoppte Container, verwaiste Images, Build-Cache (zuerst docker system df; lösche nie Volumes)
- Paket-Caches: npm, pnpm, yarn, pip, Homebrew, Cargo, Gradle, CocoaPods
- Xcode DerivedData, alte Simulatoren, iOS DeviceSupport
- node_modules, target/, .venv in Projekten, die seit über 30 Tagen unberührt sind
- git-Worktrees ohne nicht committete Änderungen und ohne ungepushte Commits (behalte die Branches)
- Lokale KI-Modelle, die ich seit 30 Tagen nicht benutzt habe (Ollama, LM Studio, Hugging-Face-Cache)

Niemals anfassen: {protected}
Lösche nie etwas mit nicht committeten git-Änderungen. Leere nie den Papierkorb. Benutze nie sudo. Wenn du nicht sicher bist, ob sich etwas wiederherstellen lässt, lass es und erwähne es.

Die größten Ordner im Moment:
{disk_snapshot}

Arbeite die Liste ab und beginne mit dem Sichersten und Größten. Prüfe nach jedem Entfernen den freien Speicher mit einem Befehl und gib eine Zeile in genau dieser Form aus, mit docker, xcode, models, caches, projects oder other als letztem Wort:
FREED 4.2 GB docker
Hör auf, sobald der freie Speicher {target} erreicht, und fasse dann zusammen, was du entfernt hast.

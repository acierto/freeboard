Le disque de cet ordinateur {os} se remplit : {free} libres sur {total}. Fais remonter l'espace libre à {target} en supprimant ce que je peux récupérer ou dont je n'ai pas besoin. Ce chiffre est l'espace libre à atteindre, pas la quantité à supprimer.

Où chercher :
- Docker : conteneurs arrêtés, images orphelines, cache de build (d'abord docker system df ; ne supprime jamais de volumes)
- Caches de paquets : npm, pnpm, yarn, pip, Homebrew, Cargo, Gradle, CocoaPods
- Xcode DerivedData, anciens simulateurs, iOS DeviceSupport
- node_modules, target/, .venv dans les projets intacts depuis plus de 30 jours
- worktrees git sans modification non commitée ni commit non poussé (garde les branches)
- Modèles d'IA locaux inutilisés depuis 30 jours (Ollama, LM Studio, cache Hugging Face)

Ne touche jamais à : {protected}
Ne supprime jamais rien qui contient des modifications git non commitées. Ne vide jamais la corbeille. N'utilise jamais sudo. Si tu n'es pas sûr qu'une chose soit récupérable, laisse-la et signale-la.

Les plus gros dossiers en ce moment :
{disk_snapshot}

Parcours la liste en commençant par le plus sûr et le plus gros. Après chaque suppression, vérifie l'espace libre avec une commande et affiche une ligne exactement sous cette forme, avec docker, xcode, models, caches, projects ou other comme dernier mot :
FREED 4.2 GB docker
Arrête-toi dès que l'espace libre atteint {target}, puis résume ce que tu as supprimé.

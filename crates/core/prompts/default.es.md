El disco de este ordenador {os} se está llenando: {free} libres de {total}. Sube el espacio libre hasta {target} eliminando cosas que pueda recuperar o que no necesite. Esa cifra es el espacio libre al terminar, no la cantidad que hay que borrar.

Buenos sitios donde mirar:
- Docker: contenedores parados, imágenes huérfanas, caché de compilación (primero docker system df; nunca borres volúmenes)
- Cachés de paquetes: npm, pnpm, yarn, pip, Homebrew, Cargo, Gradle, CocoaPods
- Xcode DerivedData, simuladores antiguos, iOS DeviceSupport
- node_modules, target/, .venv en proyectos sin tocar desde hace más de 30 días
- worktrees de git sin cambios sin confirmar ni commits sin subir (conserva las ramas)
- Modelos de IA locales que no he usado en 30 días (Ollama, LM Studio, caché de Hugging Face)

No toques nunca: {protected}
Nunca borres nada con cambios de git sin confirmar. Nunca vacíes la papelera. Nunca uses sudo. Si no sabes con seguridad si algo se puede recuperar, déjalo y menciónalo.

Las carpetas más grandes ahora mismo:
{disk_snapshot}

Recorre la lista empezando por lo más seguro y grande. Después de cada eliminación, comprueba el espacio libre con un comando e imprime una línea exactamente con esta forma, con docker, xcode, models, caches, projects u other como última palabra:
FREED 4.2 GB docker
Para en cuanto el espacio libre llegue a {target} y luego resume lo que has eliminado.

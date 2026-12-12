# Secrets (lignes 2 et suivantes de l'entrée standard)

Spec §5.2, §8.1. Un secret par ligne, après la ligne du plan, jusqu'à la fin
de l'entrée :

```
{"id":"demo:pin","value":"correct horse \"battery\" staple"}
```

| Champ | Type | Règle |
|---|---|---|
| `id` | texte | `[a-z0-9][a-z0-9:._-]*`, 64 caractères au plus ; ne contient rien de secret |
| `value` | texte UTF-8 | 4096 octets au plus ; échappé selon JSON |

Aucun autre champ. Règles vérifiées par `decode_helper_input` :

- les identifiants reçus sont **exactement** ceux de `plan.secrets` : un
  secret manquant, en trop ou en double fait refuser le plan (code `2`) ;
- 64 secrets au plus ;
- une ligne vide n'est permise qu'en toute fin d'entrée ;
- les messages d'erreur ne citent jamais la valeur.

Les actions des panneaux désignent un secret par son identifiant (ex.
`{"type":"write_secret_digest","secret":"demo:pin"}`) ; le handler du
panneau le cherche dans le `SecretStore` et refuse l'action s'il manque.

Côté mémoire : l'interface encode dans un tampon effacé à la libération
(`Zeroizing`), le helper garde les valeurs dans des `SecretString`
(`secrecy`), sans `Debug`/`Display` en clair, effacées à la libération. Aucun
secret dans les arguments, les fichiers temporaires, les journaux, les
événements, les panics ni `last-apply.json`.

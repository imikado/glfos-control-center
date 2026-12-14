# Sorties de `smbclient -L … -g` (TEST-12)

Fichiers au format réel de `smbclient -L <hôte> -g` (lignes `Type|Nom|Commentaire`)
et messages d'erreur `NT_STATUS_*` de Samba 4.x. Ils sont **construits à la
main** : l'environnement de test n'ouvre aucune connexion réseau, donc rien
n'a été capturé sur un vrai serveur. À remplacer par de vraies captures
(anonymisées) dès qu'un serveur de test est disponible.

`capture.sh` est le faux `smbclient` : il enregistre ses arguments et la
variable `PASSWD`, sans rien ouvrir.

# Variante construite : mise en forme inhabituelle et pièges pour les lectures
# par expression régulière.
#   imports = [ ./not-a-real-import.nix ];   <- dans un commentaire
#   networking.firewall.allowedTCPPorts = [ 1 ];  <- dans un commentaire
{lib,config,pkgs,...}:
let msg = "imports = [ ./samba.nix ]; firewall.nix"; in {
	environment.etc."glf-note.txt".text = msg;   # tabulation en début de ligne
  /* commentaire bloc { avec accolade } */
  services.openssh = { enable = false; };
  networking.firewall.allowedTCPPorts = [ 8080 ];
  networking.firewall.allowedUDPPortRanges = [
    { from = 60000; to = 60010; }
  ];
  environment.systemPackages = with pkgs; [ htop ];}

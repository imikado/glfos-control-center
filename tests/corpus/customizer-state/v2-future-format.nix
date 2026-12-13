# Variante construite : format d'une version future, à refuser sans réécrire.
{
  format = "glf-customizer-state-v2";
  profile = "mini";
  overrides = {
    "gaming.enable" = true;
  };
  newSection = { foo = "bar"; };
}

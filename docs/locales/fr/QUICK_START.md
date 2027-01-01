# Guide de démarrage CipherClipboard

Bienvenue ! CipherClipboard mémorise discrètement tout ce que vous copiez afin que vous puissiez le retrouver et le réutiliser plus tard. Votre historique est stocké dans un coffre local chiffré.

## 1. Premiers pas

1. Copiez du texte, un lien, un extrait de code, une couleur ou une image dans n'importe quelle application.
2. Ouvrez CipherClipboard. L'élément copié apparaît en haut de la liste.
3. Utilisez la barre de recherche pour retrouver un ancien élément. Les mots séparés par des espaces doivent tous correspondre (contenu, libellés, notes et application source, par exemple `chrome facture`), et les `"expressions entre guillemets"` recherchent le texte exact. Les onglets filtrent par type : **Texte**, **Liens**, **Code**, **Couleurs**, **Images** et **Épinglés**.
4. Sélectionnez un élément ou cliquez sur **Copier** pour le remettre dans le presse-papiers, puis collez-le dans votre application. Les éléments marqués **Formaté** conservent leur mise en forme d'origine dans les applications de texte riche ; `Shift+Entrée` copie toujours en texte brut (vous pouvez désactiver la mise en forme dans **Paramètres → Général → Comportement**).

CipherClipboard fonctionne en arrière-plan. Utilisez le raccourci **Afficher / masquer la fenêtre** : `⌘⇧V` sur macOS ou `Ctrl+Shift+V` sur Windows/Linux. Par défaut, la fenêtre s'affiche à côté du pointeur, sur l'écran où vous travaillez — désactivez **Ouvrir à la position du curseur** dans **Paramètres → Général → Comportement** pour conserver sa dernière position. Vous pouvez modifier ou désactiver les raccourcis dans **Paramètres → Raccourcis**, et activer **Lancer au démarrage** dans **Paramètres → Général**. Consultez la carte épinglée **Raccourcis clavier** pour la liste complète.

## 2. Conserver vos éléments utiles

- **Épinglez** un élément depuis sa carte ou le menu `⋯`. Les éléments épinglés ne sont jamais purgés automatiquement ni supprimés par **Tout effacer**. Retrouvez-les à tout moment dans l'onglet **Épinglés**.
- Ajoutez un **libellé** ou des **notes** depuis le menu de la carte pour retrouver facilement un élément.
- Supprimez un élément depuis sa carte ou en appuyant sur `Suppr` ; un bandeau **Annuler** de 5 secondes (ou `⌘/Ctrl+Z` lorsque la recherche est vide) permet de le restaurer instantanément.
- **Aperçu rapide / Vue partagée :** Élargissez la fenêtre (`≥ 720 px`) pour inspecter l'élément sélectionné côte à côte, ou appuyez sur `Espace` (hors saisie) ou cliquez sur l'icône œil pour afficher le code coloré complet, les tableaux Excel/TSV formatés et les captures zoomables avec texte OCR sélectionnable.

Cette carte de démarrage est elle-même épinglée. Gardez-la comme aide-mémoire ou supprimez-la quand vous n'en avez plus besoin : elle ne sera pas réajoutée.

## 3. Outils pratiques

- **Liens :** Copiez une adresse web puis cliquez sur son bouton d'ouverture pour la visiter.
- **Application source :** Les cartes affichent `via <app>` lorsque l'application d'origine est détectée (macOS, Windows, X11 — pas Wayland). Tapez son nom dans la recherche pour filtrer, ou désactivez l'option dans **Paramètres → Coffre et sécurité**.
- **Images :** Ouvrez le menu `⋯` d'une image (ou l'Aperçu rapide) pour appliquer des actions d'image intégrées ou des scripts image personnalisés—redimensionnement, rotation, niveaux de gris, préréglages daltonisme ou **Copier en URI de données Base64**—sans modifier l'original enregistré. Choisissez **Scanner le QR** pour afficher le contenu détecté et **Extraire le texte** pour l'OCR. Le texte des captures d'écran et les QR codes sont aussi indexés en arrière-plan pour la recherche ; configurez l'index dans **Paramètres → Coffre et sécurité**.
- **Code et texte :** Ouvrez le menu `⋯` (ou **Transformations** dans l'Aperçu rapide) pour nettoyer la mise en forme, changer la casse, trier/dédoublonner les lignes, formater JSON/DAX/Power Query, encoder en Base64, nettoyer des URL ou **Préparer pour l'IA**. Le bouton **`¶`** révèle les espaces insécables, tabulations et caractères invisibles sans modifier le texte copié. Vous pouvez aussi configurer un raccourci **Transformation rapide** dans **Paramètres → Raccourcis globaux** (texte et action/script d'image optionnel).
- **Couleurs :** Copiez une couleur comme `#4f46e5` pour afficher son aperçu et ses conversions.
- **Secrets :** Les mots de passe et jetons détectés sont masqués automatiquement. Affichez-les uniquement lorsque nécessaire.
- **Forge de mots de passe :** Ouvrez le générateur depuis la barre d'outils pour créer un mot de passe ou une phrase de passe.

## 4. Coller plusieurs éléments à la suite

Utilisez **Coller suivant** (`⌘⌥V` sur macOS ou `Ctrl+Alt+V` sur Windows/Linux) pour parcourir l'historique sans ouvrir la fenêtre. Par défaut il commence au plus récent ; vous pouvez définir le point de départ avec le contrôle **NEXT** sur une carte.

Pour coller une entrée de texte multiligne ligne par ligne, ouvrez son menu `⋯` et choisissez **Mode Formulaire : mettre N valeurs en file pour Coller suivant**. Les lignes sont mises en file dans l'ordre ; les lignes vides font avancer la séquence sans rien coller. Ce mode fonctionne aussi avec les cellules d'un tableur et les entrées tabulaires.

## 5. Aller plus loin

- **Mode Minimaliste :** Une vue compacte recherche + liste dense.
- **Historique shell** (macOS et Windows) : Recherchez vos commandes terminal passées et épinglez les plus utiles depuis **Paramètres → Outils développeur** ou l'onglet **Épinglés** vide.
- **Scripts Rhai :** Copiez la carte épinglée **Rhai Script Generation Prompt** dans un assistant IA, remplacez le dernier bloc par votre besoin, puis enregistrez le fichier `.rhai` dans `<app_data>/transforms/`.
- **Atelier de transformation :** Enchaînez plusieurs transformations étape par étape, appliquez des actions d'image intégrées ou des scripts image sur une étape image (avec Annuler/Rétablir), utilisez **Rechercher et remplacer** (`⌘/Ctrl+H`) avec détection et insertion rapide des caractères spéciaux ou invisibles (NBSP, tabulations, CRLF, caractères sans chasse), et lancez l'OCR local sur les plateformes compatibles. **Copier en URI de données Base64** transforme une image en étape texte.
- **Paramètres → Coffre et sécurité :** Réglez la limite de stockage, l'indexation des images, l'application source, importez un historique depuis **Ditto (`Ditto.db`)**, et exportez ou restaurez une sauvegarde chiffrée. Conservez précieusement votre clé de chiffrement : sans elle, une sauvegarde ne peut pas être ouverte.

### Rappel de confidentialité

Évitez de copier des données sensibles sur un appareil partagé. Même si le coffre est chiffré, toute personne ayant accès à votre session déverrouillée peut consulter son contenu. CipherClipboard respecte les marqueurs de confidentialité des gestionnaires de mots de passe compatibles.

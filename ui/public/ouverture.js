/*
 * Avant la première image, et donc hors du programme principal (qui est un module, chargé après) :
 *  - l'ouverture ne se joue qu'une fois par lancement, pas quand la page est rechargée ;
 *  - sur Android 12 et plus, le système a déjà montré le logo : la page le reprend au même endroit.
 */
(function () {
  var root = document.documentElement;
  try {
    if (sessionStorage.getItem('xenaris.ouvert')) return root.classList.remove('opening');
  } catch {
    // Pas de stockage : l'ouverture se rejouera, rien de grave.
  }
  try {
    var shift = window.XenarisAndroid ? window.XenarisAndroid.ouverture() : '';
    // L'écran a été recréé (changement de thème) : déjà jouée.
    if (shift === 'deja') return root.classList.remove('opening');
    if (shift !== '' && isFinite(Number(shift))) {
      root.classList.add('android-splash');
      root.style.setProperty('--opening-shift', Number(shift) + 'px');
    }
  } catch {
    // Coquille plus ancienne que la page : l'ouverture complète se joue.
  }
})();

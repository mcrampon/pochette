# Teksty Pochette na komputerze, po polsku.

## Główne okno

search-qobuz = Szukaj w Qobuz
main-menu = Menu główne
now-playing = Teraz odtwarzane
tab-discover = Odkrywaj
tab-albums = Albumy
menu-stats = Statystyki słuchania
menu-sign-out = Wyloguj się
previews-only = To konto może odtwarzać tylko 30-sekundowe fragmenty.

## Uruchamianie i logowanie

unreachable = Nie można połączyć się z Qobuz
try-again = Spróbuj ponownie
sign-in-tagline = Twoja biblioteka Qobuz, album po albumie.
sign-in = Zaloguj się przez Qobuz
sign-in-hint =
    Logowanie otworzy Qobuz w przeglądarce.
    Wymaga subskrypcji Qobuz.
sign-in-continue = Kontynuuj w przeglądarce
sign-in-continue-hint =
    Zaloguj się do Qobuz w karcie przeglądarki, która właśnie się otworzyła.
    Gdy tylko skończysz, Pochette przejdzie dalej.
sign-in-open-again = Otwórz przeglądarkę ponownie
sign-in-copy-link = Kopiuj link
sign-in-cancel = Anuluj
session-expired = Sesja wygasła. Zaloguj się ponownie.
sign-in-cannot-save = Nie można zapisać sesji: { $error }
sign-in-timed-out = Logowanie trwało zbyt długo. Spróbuj ponownie.

## Ustawienia

settings = Ustawienia
settings-language = Język
settings-language-system = Język systemu
settings-language-restart = Pochette użyje go przy następnym uruchomieniu.
settings-playback = Odtwarzanie
settings-normalize = Normalizuj głośność
settings-normalize-detail = Podgłaśnia lub ścisza każdy album jako całość, żeby wszystkie brzmiały mniej więcej równie głośno. W obrębie albumu utwory zachowują głośność z masteringu.
settings-devices = Urządzenia

## Urządzenia, w ustawieniach

devices-about = Sparowane urządzenia przekazują sobie nawzajem, czego słuchasz, na potrzeby statystyk i liczby odtworzeń, gdy tylko są w tej samej sieci.
devices-paired = Sparowane urządzenia
devices-in-background = Synchronizuj także po zamknięciu Pochette
devices-pair-a-device = Sparuj urządzenie
devices-pair-hint = Otwórz ustawienia Pochette również na drugim urządzeniu, a pojawi się ono tutaj.
devices-looking = Szukanie urządzeń w tej sieci…
devices-by-address = Sparuj przez adres
devices-address = Adres urządzenia, np. 192.168.1.20
devices-pair = Sparuj
devices-firewall =
    Jeśli urządzenia nie mogą się znaleźć, przeszkodą może być sieć lub zapora. Pochette potrzebuje portu TCP { $port } do synchronizacji i portu UDP 5353 do wyszukiwania urządzeń.
devices-pair-with = Sparuj z urządzeniem { $name }
devices-cancel = Anuluj
devices-paired-with = Sparowano z urządzeniem { $name }.
devices-not-paired = Nie sparowano z urządzeniem { $name }.
devices-declined = Urządzenie { $name } odrzuciło parowanie.
devices-pairing-failed = Nie można sparować z urządzeniem { $name }: { $reason }
devices-syncing = Synchronizowanie…
# $when: „3 minuty temu”, „wczoraj”, „w marcu”.
devices-synced = Zsynchronizowano { $when }
devices-synced-error = Zsynchronizowano { $when }. { $error }
devices-not-synced = Jeszcze nie zsynchronizowano
devices-forget = Zapomnij
devices-forget-tooltip = Zakończ synchronizację z tym urządzeniem
devices-cannot-change = Nie można tego zmienić: { $error }
devices-connecting = Łączenie…
devices-confirm = Sprawdź, czy urządzenie { $name } pokazuje ten sam kod, a potem sparuj na obu.
devices-waiting = Czekanie na potwierdzenie z urządzenia { $name }…
sync-no-bus = Synchronizacja wymaga magistrali sesji D-Bus: { $error }
sync-cannot-start = Nie można uruchomić synchronizacji: { $error }
sync-no-answer = usługa nie odpowiedziała

## Wszędzie

back = Wstecz
play = Odtwórz
pause = Wstrzymaj
previous = Poprzedni
next = Następny
see-all = Pokaż wszystko
favorite-add = Dodaj do swoich albumów
favorite-remove = Usuń ze swoich albumów
genres = Gatunki
genres-all = Wszystkie gatunki
decades = Dekady
decades-all = Wszystkie dekady
# Dekada według pierwszego roku: „Lata 1970”.
decade = Lata { $decade }
sort-by = Sortowanie: { $sort } · { $order }
sort-picked = { $sort } · { $order }

## Karta Albumy

albums-cannot-load = Nie można wczytać albumów
albums-none = Brak zapisanych albumów
albums-none-hint = Tutaj pojawią się albumy dodane do ulubionych w Qobuz.
albums-search = Szukaj albumów, wykonawców, wytwórni
albums-random = Odtwórz losowy album
albums-random-filtered = Odtwórz losowy album spośród tych
albums-no-match = Brak pasujących albumów
albums-clear-filters = Wyczyść wyszukiwanie i filtry

## Karta Odkrywaj

discover-cannot-load = Nie można wczytać sekcji Odkrywaj
discover-section-cannot-load = Nie można wczytać tych albumów
discover-section-empty = Brak albumów
discover-new-releases = Nowości
discover-press-awards = Wyróżnienia prasy
discover-album-of-the-week = Album tygodnia
discover-ideal-discography = Idealna dyskografia

## Wyszukiwanie w Qobuz

search-query = „{ $query }”
search-failed = Nie można przeszukać Qobuz
search-nothing-found = Nic nie znaleziono
search-no-albums = Nie znaleziono albumów
search-artists = Wykonawcy

## Album

album-cannot-load = Nie można wczytać utworów: { $error }
album-about = O albumie
album-copy-link = Kopiuj link
album-link-copied = Skopiowano link
# $plays: „12 odtworzeń”, $last: „wczoraj”.
album-played = { $plays } · ostatnio odtwarzany { $last }
hi-res = Hi-Res
album-disc = Płyta { $number }
track-unavailable = Niedostępny do streamingu

## Wykonawca

artist-kicker = Wykonawca
artist-more = Więcej
artist-less = Mniej
artist-cannot-load = Nie można wczytać wykonawcy: { $error }
artist-no-albums = Brak albumów tego wykonawcy dostępnych do streamingu.
artist-similar = Podobni wykonawcy
releases-albums = Albumy
releases-eps-singles = EP-ki i single
releases-live = Na żywo
releases-compilations = Kompilacje
releases-other = Inne wydania
releases-cannot-load = Nie można wczytać tych albumów
releases-empty = Brak albumów

## Teraz odtwarzane

now-playing-quality = Jakość
now-playing-show-cover = Pokaż okładkę
now-playing-show-lyrics = Pokaż tekst
now-playing-position = Pozycja
now-playing-volume = Głośność
now-playing-tracks = Utwory
output = Wyjście
output-default = Domyślne wyjście systemu
quality-best = Najlepsza jakość
quality-hint = Każdy utwór gra w najlepszej dostępnej jakości, nie wyższej niż wybrana i niż pozwala twoja subskrypcja.
quality-mp3 = MP3 · 320 kb/s
quality-cd = CD · 16 bitów / 44,1 kHz
quality-hi-res-96 = Hi-Res · do 24 bitów / 96 kHz
quality-hi-res-192 = Hi-Res · do 24 bitów / 192 kHz
quality-mp3-playing = MP3 · 320 kb/s
playback-cannot-start = Nie można rozpocząć odtwarzania: { $error }
playback-cannot-stream = Nie można odtworzyć „{ $title }”: { $error }
lyrics-failed = Nie można wczytać tekstu
lyrics-none = Brak tekstu dla tego utworu
lyrics-instrumental = Utwór instrumentalny

## Statystyki słuchania

stats-year = Rok
stats-month = Miesiąc
stats-all-time = Od początku
stats-whole-year = Cały rok
stats-top-albums = Top albumy
stats-top-artists = Top wykonawcy
stats-top-genres = Top gatunki
stats-nothing = Jeszcze nic nie odtworzono
stats-nothing-hint = Odtwórz kilka albumów: tutaj pojawi się, ile słuchasz, a także twoje top albumy, wykonawcy i gatunki.
stats-listened = Czas słuchania
stats-album-plays = Odtworzenia albumów
stats-artists = Wykonawcy
stats-by-year = Według lat
stats-by-month = Według miesięcy
stats-by-day = Według dni
# Dzień miesiąca, z miesiącem w dopełniaczu: „3 marca”.
stats-day =
    { $day } { $number ->
        [1] stycznia
        [2] lutego
        [3] marca
        [4] kwietnia
        [5] maja
        [6] czerwca
        [7] lipca
        [8] sierpnia
        [9] września
        [10] października
        [11] listopada
        [12] grudnia
       *[other] { $month }
    }
stats-bar = { $name }: { $time }
stats-share = { $percent }%

## Track

track-heading = Pojedynczy utwór?
track-albums-only = Pochette uważa, że utwory należą do swoich albumów, w kolejności wybranej przez artystę. Wyjęcie jednego to jak czytanie tylko jednego rozdziału powieści.
track-on-album = „{ $track }” czeka na ciebie na albumie { $album }, dokładnie tam, gdzie umieścił go artysta.
track-open-album = Otwórz album
track-cannot-load = Nie można znaleźć albumu tego utworu: { $error }

## Local files

albums-local = Lokalne
albums-local-tooltip = Tylko albumy z własnych plików
album-local-gone = Tego albumu nie ma już w folderach z muzyką.
album-fetch = Pobierz
album-on-device = Na urządzeniu { $device }
album-fetch-no-folder = Najpierw dodaj folder do biblioteki w ustawieniach: tam trafiają albumy z innych urządzeń.
album-fetch-where = Gdzie go zapisać?
album-fetch-where-detail = Albumy z innych urządzeń trafiają do jednego z folderów biblioteki.
album-fetch-cancel = Anuluj
album-fetch-failed = Nie można pobrać: { $error }
playback-local-gone = Tego pliku nie ma już w folderach z muzyką.
settings-local = Pliki lokalne
settings-local-detail = Albumy z tych folderów i folderów w nich zawartych pojawiają się wśród albumów. Pochette odczytuje ich tagi i śledzi zmiany w folderach.
settings-local-add = Dodaj folder…
settings-local-remove = Usuń
settings-local-pick = Dodaj folder z muzyką

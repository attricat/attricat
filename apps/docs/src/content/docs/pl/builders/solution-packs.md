---
title: Instalacja i obsługa pakietów rozwiązań
description: Bezpieczne sprawdzanie, planowanie, stosowanie i obsługa istniejących pakietów rozwiązań.
---

Pakiet rozwiązania to wersjonowane archiwum `.tar.zst` dostarczone przez wydawcę. Przygotowuje nową instalację do konkretnego zastosowania: może dostarczać Schematy, konteksty i kanały publikacji, reguły, przepływy pracy, zapisane wyszukiwania, nawigację, układ rozszerzeń, tłumaczenia etykiet, zasoby graficzne, wskazówki i opcjonalne dane przykładowe.

Po zastosowaniu pakietu użytkownicy pracują z jego zasobami przez zwykłe funkcje Attricat. Nie trzeba utrzymywać działającej usługi pakietu. Pakiet nie jest właścicielem zasobów i ich nie synchronizuje. Instalację można wycofać, dopóki nic poza pakietem od niej nie zależy; zobacz [Wycofanie instalacji](#wycofanie-instalacji).

Oficjalne pakiety wraz ze źródłami i przewodnikiem tworzenia własnych są w [repozytorium solution-packs](https://github.com/attricat/solution-packs) na licencji MIT.

## Instalacja w przeglądarce

**Zarządzanie → Rozwiązania** pokazuje pakiety oferowane przez oficjalny rejestr Attricat i pakiety zainstalowane w obszarze roboczym. Nowy obszar roboczy proponuje tę samą listę jako pierwszy krok strony powitalnej.

1. Wybierz **Skonfiguruj** przy pakiecie. Zdecyduj, czy dodać jego przykładowe rekordy, a jeśli domyślny prefiks kodów jest zajęty, wybierz inny.
2. **Sprawdź instalację** planuje pakiet bez zmieniania obszaru roboczego. Podsumowanie pokazuje, co zostanie utworzone, oraz każde rozszerzenie instalowane przez pakiet wraz z nadawanymi mu uprawnieniami. W razie konfliktów pokazuje je zamiast tego i pozwala wrócić do opcji.
3. **Zainstaluj** działa w tle; strona pokazuje postęp każdego pakietu i można ją opuścić. Pakiet wymagający innych pakietów najpierw instaluje je po kolei i zatrzymuje się przy pierwszym błędzie. Jeśli pakiet instalowany po pierwszym potrzebuje rozszerzenia, instalacja zatrzymuje się, zanim cokolwiek nada, i pokazuje podsumowanie tego pakietu; **Kontynuuj instalację** je akceptuje.
4. Po zakończeniu **Następne kroki** pokazują listę kontrolną i przewodnik pakietu.

Oferowane i instalowane są tylko wydania sprawdzone przez rejestr, w przypiętej przez niego wersji i z przypiętym skrótem. **Spróbuj ponownie** przy zatrzymanej instalacji kontynuuje ją od pierwszego niezainstalowanego pakietu. W obszarze roboczym trwa naraz tylko jedna instalacja. Pakiety zastosowane przez CLI również pojawiają się na liście zainstalowanych.

Dalsza część strony opisuje te same kroki w CLI, które stosuje dostarczone przez Ciebie archiwum.

## Zanim zaczniesz

- Do pracy z CLI pobierz archiwum od zaufanego wydawcy i przeczytaj informacje o wydaniu. Pakiety pobiera tylko instalacja w przeglądarce i tylko w wydaniach przypiętych w oficjalnym rejestrze.
- Zaloguj się przez CLI do odpowiedniego obszaru roboczego. Obsługa pakietów wymaga `solution_packs.manage`, domyślnie dostępnego właścicielom i administratorom.
- Nieznane pakiety testuj w jednorazowym obszarze roboczym, szczególnie z danymi przykładowymi.
- Pakiet może zainstalować wymagane rozszerzenia z oficjalnego rejestru rozszerzeń Attricat. Zastosowanie pakietu instaluje je, konfiguruje, nadaje im uprawnienia i włącza je bez osobnego zatwierdzania. Zobacz [Rozszerzenia](#rozszerzenia).

Jeśli archiwum zostanie odrzucone, poproś wydawcę o zgodne wydanie zamiast samodzielnie je edytować lub przepakowywać.

## 1. Sprawdź

```sh
acli solution-pack inspect --file pack.tar.zst
```

Serwer sprawdza archiwum i zwraca jego identyfikator, wersję, skrót, podsumowanie zasobów i ostrzeżenia dotyczące danych przykładowych. Podsumowanie `seeds` wymienia pakiety wymagane przez ten pakiet, deklarowane konteksty i kanały, reguły i przepływy pracy wraz z informacją, czy zostaną włączone, oraz zapisane wyszukiwania. Nie tworzy zasobów ani nie zapisuje archiwum. Poprawna walidacja nie gwarantuje, że pakiet jest odpowiedni dla Twojego obszaru roboczego.

## 2. Zaplanuj

```sh
acli solution-pack plan create --file pack.tar.zst \
  --prefix example --blueprint-publication publish
acli solution-pack plan get <plan-id>
```

Planowanie zapisuje niezmienny plan próbny bez zmieniania zasobów katalogu. Sprawdź gotowość, akcje, konflikty i wymagania dotyczące rozszerzeń. Wymaganie ze statusem `install` wskazuje oficjalne wydanie, które zostanie zainstalowane, oraz uprawnienia, które otrzyma.

- `--prefix` tworzy kody nowych Schematów, takie jak `example_product`. Użyj od 1 do 32 małych liter, cyfr lub podkreśleń; zacznij literą i nie kończ podkreśleniem.
- `--blueprint-publication` przyjmuje `draft` lub `publish`. Nawigacja, dane przykładowe oraz Schematy, których kolumny tabeli lub ścieżki `default_from` odczytują inny Schemat pakietu, mogą wymagać opublikowanych Schematów, więc wybór `draft` może zablokować taki pakiet (na przykład `draft_default_from_target_unpublished`). Przy `publish` zastosowanie planu najpierw tworzy Schematy odczytywane przez te ścieżki.
- `--include-sample-data` jawnie wybiera fikcyjne rekordy przykładowe. Pomiń tę opcję, jeśli ich nie potrzebujesz.

| Akcja | Znaczenie |
| --- | --- |
| `create` | Utworzenie Schematu, kontekstu, kanału publikacji, reguły, przepływu pracy, zapisanego wyszukiwania, zasobu graficznego lub wybranego rekordu przykładowego. |
| `map` | Ponowne użycie jawnie wskazanego zgodnego zasobu lub kontekstu albo zasobu zainstalowanego przez wymagany pakiet. |
| `append` | Dodanie wpisów nawigacji (wraz z używanymi sekcjami, po sekcjach obszaru roboczego), układu rozszerzeń lub tłumaczeń. |
| `satisfied` | Żądane ustawienie lub kanał publikacji już istnieje w dokładnie tej postaci. |
| `skip` | Pominięcie niedostępnego elementu opcjonalnego. |
| `conflict` | Obecny stan obszaru roboczego uniemożliwia operację. |
| `blocked` | Wymaganie nie jest spełnione lub zmiana nie jest obsługiwana. |

Można zastosować tylko gotowe plany. Plan wygasa po 24 godzinach, jeśli jego stosowanie jeszcze się nie rozpoczęło.

### Reguły, przepływy pracy i zapisane wyszukiwania

- **Reguły** są tworzone dla Schematów pakietu. Są wyłączone, chyba że pakiet je włącza; podsumowanie planu pokazuje, które zostaną włączone, a pozostałe są wyłączone, dopóki ich nie włączysz. Reguły wymagają opublikowanych Schematów, więc `--blueprint-publication draft` blokuje regułę dla nowo tworzonego Schematu.
- Reguła, która **odrzuca nieprawidłowe zmiany**, nie jest włączana dla Schematu wskazanego przez Ciebie lub użytego ponownie, ponieważ ten Schemat może już mieć rekordy. Zostaje zainstalowana jako wyłączona, a podsumowanie planu pokazuje `enable_deferred_reason: enforcing_rule_requires_dry_run`. Uruchom regułę w trybie próbnym, przejrzyj wyniki i włącz ją tak jak każdą inną regułę.
- **Przepływy pracy** są zawsze publikowane. Podsumowanie planu pokazuje, które zostaną włączone; pozostałe są wyłączone, dopóki ich nie włączysz.
- **Zapisane wyszukiwania** są udostępniane całemu obszarowi roboczemu i pojawiają się na liście **Zapisane wyszukiwania** w Przeglądarce rekordów. Właścicielem wyszukiwań utworzonych przez stosowany plan jesteś Ty. Gdy pakiet instaluje operator wdrożenia w nowym obszarze roboczym, ich właścicielem jest właściciel obszaru roboczego. Wyszukiwanie, które z kodami Twojego obszaru roboczego byłoby nieprawidłowe, na przykład większe niż 32 KiB po podstawieniu długiego kodu kontekstu, jest blokowane jako `saved_search_state_invalid`, a `invalid_state_reason` w podsumowaniu planu podaje przyczynę.

Kody nowych reguł i przepływów pracy zaczynają się od Twojego prefiksu. Włączone reguły i przepływy pracy reagują na późniejsze zmiany, także na rekordy przykładowe tworzone przez ten sam plan, dlatego przejrzyj je przed zastosowaniem. Po instalacji są zwykłymi zasobami, którymi zarządzasz jak zwykle.

## 3. Rozwiąż konflikty

W przypadku zajętego kodu wybierz inny prefiks albo jawnie wskaż dokładnie zgodny opublikowany Schemat. Używaj kluczy zasobów z wyniku sprawdzania archiwum i instrukcji instalacji wydawcy:

```sh
acli solution-pack plan create --file pack.tar.zst --prefix example \
  --blueprint-publication publish \
  --map blueprints/product=shared_product
```

Aby ponownie użyć dokładnie zgodnego zasobu graficznego, najpierw znajdź jego identyfikator:

```sh
acli presentation-asset list
acli presentation-asset get <asset-id>
acli solution-pack plan create --file pack.tar.zst --prefix example \
  --blueprint-publication publish \
  --map-asset assets/brand-logo=<asset-id>
```

Istniejące zasoby musisz wskazać jawnie; Attricat nie nadpisuje ich po cichu. Jeśli wymaganie dotyczące rozszerzenia jest zablokowane, rozwiąż problem przez standardowe zarządzanie rozszerzeniami i utwórz nowy plan.

### Konteksty i kanały publikacji

Pakiet może tworzyć [konteksty](/pl/guides/contexts/), na przykład dla rynków lub języków, i ustawiać niektóre z nich jako [kanały publikacji](/pl/guides/publishing/). Nowe konteksty otrzymują kody z prefiksem, takie jak `example_pl`. Aby użyć istniejącego kontekstu, wskaż go:

```sh
acli context list
acli solution-pack plan create --file pack.tar.zst --prefix example \
  --blueprint-publication publish \
  --map-context contexts/poland=PL
```

Kanał może wymagać spełnienia niektórych reguł pakietu lub poprawności rekordu, zanim rekord zostanie w nim opublikowany; podsumowanie planu je wymienia (`required_rule_codes`, `require_valid_record`). Kanał jest planowany po tych regułach. Kanał, którego wymaganej reguły nie da się utworzyć ani znaleźć, jest blokowany jako `dependency_not_creatable`. Wymagana reguła zainstalowana jako wyłączona nie jest uwzględniana w kontrolach kanału, dopóki jej nie włączysz.

Wskazany kontekst jest używany bez zmian. Jeśli pakiet oczekuje, że będzie kanałem, istniejący kanał o dokładnie takich samych ustawieniach, łącznie z wymaganymi sprawdzeniami, ma status `satisfied`, a brakujący zostanie utworzony. Kanał o innych ustawieniach, na przykład wyłączony, gdy pakiet oczekuje włączonego, powoduje konflikt `publication_channel_mismatch`: zmień kanał samodzielnie albo nie wskazuj tego kontekstu. Reguły, zapisane wyszukiwania i wartości przykładowe przypisane do kontekstu pakietu używają utworzonego lub wskazanego kontekstu.

### Wymagane pakiety

Pakiet może zależeć od innych pakietów, na przykład aby współdzielić Schemat dostawcy. Plan pokazuje każdy z nich jako akcję `prerequisite`:

- `map`: ponownie używana jest ukończona instalacja wymaganego pakietu w akceptowanej wersji.
- `blocked` z `prerequisite_missing` lub `prerequisite_incompatible`: najpierw zainstaluj odpowiednią wersję wymaganego pakietu, a potem utwórz nowy plan.

Schematy współdzielone z wymaganym pakietem są ponownie używane tylko wtedy, gdy nadal są dokładnie zgodne (`prerequisite_blueprint_match`). Jeśli ktoś zmienił lub usunął taki Schemat, plan zgłasza konflikt zamiast tworzyć kopię. Attricat nigdy nie instaluje wymaganych pakietów za Ciebie.

### Rozszerzenia

Gdy wymagane rozszerzenie nie jest zainstalowane, planowanie wybiera najnowsze wydanie z zakresu wersji pakietu z oficjalnego rejestru Attricat. Rejestry dodane w obszarze roboczym nie są używane. Planowanie wymaga dostępu do oficjalnego rejestru, ale niczego nie instaluje.

Zastosowanie planu instaluje dokładnie to wydanie przed pozostałymi krokami. Konfiguruje je zgodnie z pakietem, nadaje uprawnienia wymagane przez wydanie i włącza je. Każda zmiana trafia do historii cyklu życia rozszerzenia i do dziennika audytu. Jeśli wydanie zmieniło się od przejrzenia planu, zastosowanie zostaje przerwane; utwórz nowy plan.

Pakiety nie zmieniają istniejących instalacji. Zgodna instalacja spełnia wymaganie niezależnie od tego, czy jest włączona. Niezgodna wersja, instalacja w kwarantannie lub inna konfiguracja blokuje plan; pakiet nigdy nie aktualizuje ani nie rekonfiguruje zainstalowanego rozszerzenia. Rozszerzenia zainstalowane przez pakiet są zwykłymi instalacjami, którymi zarządzasz, które wyłączasz lub usuwasz jak zwykle.

## 4. Zastosuj i zweryfikuj

```sh
acli solution-pack apply <plan-id>
acli solution-pack applications list
acli solution-pack applications get <application-id>
acli solution-pack checks list <application-id>
acli solution-pack checks get <application-id> <run-id>
acli solution-pack checks rerun <application-id>
```

Zastosowanie przyjmuje tylko identyfikator przejrzanego planu. Serwer ponownie sprawdza stan obszaru roboczego przed każdym krokiem. Wykonaj kroki z listy kontrolnej konfiguracji i wypróbuj scenariusz biznesowy pakietu.

Kontrole są informacyjne. Negatywny wynik nie cofa zasobów ani nie blokuje ukończonego zastosowania. Historia zawiera informacje o utworzonych lub ponownie użytych zasobach; nie śledzi późniejszych zmian użytkowników.

## Ponawianie i odzyskiwanie

Jeśli stosowanie pakietu zostało przerwane lub zakończyło się błędem, który pozwala na wznowienie, ponów je z tym samym identyfikatorem planu. Serwer sprawdza ukończone kroki i kontynuuje pozostałe bez tworzenia duplikatów; każdy kontekst, kanał, reguła, przepływ pracy i zapisane wyszukiwanie powstaje razem z zapisem swojego kroku. Rozpoczęte stosowanie można wznowić po wygaśnięciu planu, dopóki nie upłynie termin przechowywania jego danych. Jeśli Schemat utworzony przez plan zyska rekordy, zanim wznowione stosowanie dojdzie do egzekwowanej reguły tego Schematu, ten krok kończy się błędem `rule_dry_run_required`; uruchom regułę w trybie próbnym i włącz ją samodzielnie.

Jeśli zmiany w obszarze roboczym unieważniły plan, przejrzyj ukończone kroki i diagnostykę przed utworzeniem kolejnego. Jeśli późniejszy krok zakończy się trwałym błędem, wcześniejsze udane zapisy pozostają w obszarze roboczym; Attricat ich nie wycofuje.

## Opcjonalne dane przykładowe

Dodaj `--include-sample-data` podczas planowania dopiero po przeczytaniu ostrzeżenia. Rekordy przykładowe powstają na podstawie opublikowanych Schematów i otrzymują widoczne oznaczenie danych przykładowych. Ich wartości trafiają do kontekstu domyślnego albo, jeśli tak przewiduje pakiet, do jednego z jego kontekstów. Rekordy przykładowe mogą też mieć dołączone pliki z pakietu, na przykład obrazy lub dokumenty PDF; planowanie przesyła je do zwykłego magazynu plików, a w rekordach przykładowych pojawiają się jako zwykłe pliki. Attricat sprawdza typ każdego pliku i reguły plików atrybutu, ale nie potrafi ocenić, czy jego treść jest fikcyjna. Są zwykłymi rekordami: ich tworzenie zapisuje audyt i zdarzenia `record.created.v1`, może uruchamiać aktywne przepływy pracy lub rozszerzenia i powodować skutki w systemach zewnętrznych. Wartości mogą pozostać w historii audytu i zdarzeń po usunięciu tymczasowych danych pakietu.

Sprawdzanie (`inspect`) odrzuca pakiet, którego rekordy przykładowe ustawiają status albo atrybut przypisania użytkownika lub zespołu. Odrzuca też pakiet, w którym dwa rekordy przykładowe jednego Schematu mają tę samą wartość klucza unikalnego. Rekord przykładowy kolidujący z istniejącym rekordem wskazanego lub ponownie użytego Schematu, na przykład w kluczu unikalnym, powoduje błąd swojego kroku stosowania.

Pierwszy plan z danymi przykładowymi rezerwuje dokładnie tę kombinację wydania, archiwum i zestawu danych. Drugi plan nie może wybrać tej samej kombinacji, nawet po wygaśnięciu lub porzuceniu pierwszego; zmiana prefiksu nie usuwa rezerwacji. Ponawiaj oryginalny plan. Jeśli wygaśnie przed rozpoczęciem stosowania, uzgodnij nowe wydanie z wydawcą.

Stosowanie pakietu z danymi przykładowymi można wznowić przez 30 dni od rozpoczęcia. Aby trwale je zatrzymać, podobnie jak każde inne zastosowanie, którego nie da się dokończyć:

```sh
acli solution-pack applications abandon <application-id>
```

Po porzuceniu serwer usuwa tymczasowe dane wejściowe, w tym pliki z pakietu, które nie zostały dołączone. Wcześniej utworzone rekordy i zwykła historia audytu oraz zdarzeń pozostają bez zmian. Usunięcie rekordu przykładowego usuwa go razem z wartościami we wszystkich kontekstach i plikami, jak każdy inny rekord; przechowywane pliki podlegają zwykłym zasadom przechowywania plików. Nie ma polecenia resetowania zestawu ani automatycznego sprzątania.

## Tłumaczenia

Pakiet może zawierać [tłumaczenia etykiet](/pl/builders/translations/), widoczne podczas sprawdzania jako ustawienie `workspace/lexicon`, a w planie jako akcja `append`. Zastosowanie pakietu dodaje brakujące wpisy i aktualizuje wpisy dostarczone wcześniej przez pakiet. Wpisy zapisane w obszarze roboczym, przed instalacją lub po niej, nigdy nie są nadpisywane, a edycja wpisu dostarczonego przez pakiet czyni go wpisem obszaru roboczego. Tłumaczenia nigdy nie powodują konfliktów.

## Ograniczenia i usuwanie

Pakiety nie mogą zmieniać istniejących kontekstów ani kanałów, zmieniać członkostwa lub ról, instalować rozszerzeń spoza oficjalnego rejestru, aktualizować zainstalowanych rozszerzeń, uruchamiać wykonywalnych instalatorów ani aktualizować istniejących Schematów, reguł, przepływów pracy czy zapisanych wyszukiwań.

CLI stosuje tylko podane archiwum; instalacja w przeglądarce instaluje też wymagane pakiety z rejestru. Poza [wycofaniem instalacji](#wycofanie-instalacji) administratorzy mogą edytować lub usuwać pojedyncze zasoby zwykłymi operacjami, z uwzględnieniem autoryzacji, zależności, publikacji i zasad przechowywania.

## Wycofanie instalacji

**Wycofaj instalację**, na stronie zainstalowanego pakietu lub zakończonej instalacji, usuwa to, co pakiet utworzył: jego Schematy wraz z rekordami, konteksty, kanały publikacji, reguły, przepływy pracy, zapisane wyszukiwania, nawigację, wpisy układu rozszerzeń i dostarczone przez niego tłumaczenia. Zasoby ponownie użyte z wcześniejszych pakietów lub z obszaru roboczego pozostają. Pakiety zainstalowane razem z nim, na przykład wymagane przez niego pakiety, można usunąć w tym samym kroku, jeśli nic innego ich nie potrzebuje.

Okno najpierw pokazuje dokładnie, co zostanie usunięte, w tym zasoby zmienione od instalacji i liczbę rekordów dodanych lub zmienionych przez użytkowników, którą potwierdzasz osobno. Jeśli obszar roboczy zmieni się w międzyczasie, wycofanie zostanie odrzucone, a okno pokaże nowy stan. Usuwane jest wszystko, co pokazano, albo nic.

Wycofanie jest odrzucane, dopóki coś poza pakietem od niego zależy: inny zainstalowany pakiet, Schematy, reguły lub przepływy pracy odwołujące się do jego zasobów, konteksty dodane pod jego kontekstami, rekordy spoza pakietu powiązane z jego rekordami, rekordy objęte blokadą usuwania albo ponad 10 000 rekordów. Okno wskazuje, co blokuje wycofanie.

Rozszerzenia zainstalowane przez pakiet pozostają zainstalowane; usuń je w sekcji **Rozszerzenia**, jeśli nic innego z nich nie korzysta. Rozszerzenie zachowuje ustawienia nadane przez pakiet, więc ponowna instalacja pakietu jest zablokowana, dopóki go nie usuniesz. Historia audytu pozostaje. Ponowna instalacja pakietu tworzy nowe zasoby.

## Zacznij od nowa

Dopóki obszar roboczy nie zawiera danych wartych zachowania, na przykład gdy pakiet wciąż się zmienia przed uruchomieniem produkcyjnym, właściciel może przywrócić katalog do stanu nowego obszaru roboczego i ponownie zastosować pakiet:

```sh
acli workspace reset-catalog --dry-run
acli workspace reset-catalog --confirm <login-identifier>
acli solution-pack plan create --file <archive> --prefix <prefix> --blueprint-publication publish [--include-sample-data]
acli solution-pack apply <plan-id>
```

Reset wymaga uprawnienia `workspace.manage`, które mają tylko właściciele, i działa tylko wtedy, gdy serwer pracuje w trybie konfiguracji (`ATTRICAT_SETUP_MODE=true`); w przeciwnym razie kończy się błędem `setup_mode_required`, choć `--dry-run` nadal działa. Wyłącz tryb konfiguracji, gdy wdrożenie zawiera dane warte zachowania. Resetu nie można cofnąć. Usuwa wszystkie Schematy i wszystko, co na nich zbudowano: rekordy z ich wartościami, historią, komentarzami, zatwierdzeniami, publikacjami i przesunięciami; atrybuty współdzielone; konteksty inne niż `default`; kanały publikacji; reguły i przepływy pracy z ich wykonaniami; zapisane widoki; tłumaczenia dostarczone przez pakiety; wykonania rozszerzeń, mapowania eksportu i konfigurację rozszerzeń na poziomie Schematu; plany, zastosowania i rezerwacje danych przykładowych pakietów rozwiązań; historię zdarzeń, dziennik audytu i powiadomienia. Nawigacja z jej sekcjami i układ rozszerzeń są czyszczone, więc pakiet konfiguruje je ponownie. Usuwane są nadania ról i oczekujące zaproszenia ograniczone do Schematu, rekordu lub kontekstu.

Zostają członkowie, nadania ról dla całego obszaru roboczego, role, zespoły, osobiste tokeny API, logowanie jednokrotne, zainstalowane rozszerzenia z ich konfiguracją i danymi, tłumaczenia obszaru roboczego, pliki, kolory tagów, ustawienia agenta i rozmowy z agentem. Praca, która już trwa, kończy się na następnym kroku bez ponawiania. Dziennik audytu zaczyna się od nowa jednym wpisem z liczbą wierszy usuniętych przez reset.

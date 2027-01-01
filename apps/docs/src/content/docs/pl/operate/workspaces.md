---
title: Administracja obszarem roboczym
description: Zarządzaj członkami, zespołami, rolami, zaproszeniami, nawigacją paska bocznego, tokenami API i dziennikiem audytu.
---

Obszar roboczy to jeden katalog z własnymi członkami, schematami, rekordami, kontekstami i rozszerzeniami. Obszary robocze są całkowicie odseparowane: nic nie jest między nimi współdzielone.

Większość zadań administracyjnych wykonasz w **Zarządzanie → Zarządzanie obszarem roboczym**, gdzie jest do dziesięciu kart, zależnie od Twoich uprawnień: **Członkowie**, **Zespoły**, **Role**, **Zaproszenia**, **Nawigacja**, **Kolory znaczników**, **Agent**, **Logowanie**, **Wykorzystanie** i **Eksport**.

## Logowanie

Użytkownicy logują się adresem e-mail i hasłem. Jeśli konto należy do kilku obszarów roboczych, po zalogowaniu wybierają jeden z nich, a później mogą przechodzić między nimi bez ponownego logowania, wybierając **Przełącz obszar roboczy** w menu konta. Każdy obszar roboczy ma też **identyfikator logowania**, który wygląda jak nazwa domeny, np. `acme.example` lub `default.local`. Można go podać po wybraniu **Zaloguj się do konkretnego obszaru roboczego** na stronie logowania, a strona tego obszaru pokazuje wtedy jego nazwę. Nazwa obszaru roboczego pojawia się też po najechaniu na logo Attricat i jako nagłówek panelu przeglądarki rekordów. Każdy, kto zna identyfikator, zobaczy tę nazwę na stronie logowania. Identyfikator służy wyłącznie do kierowania logowania; Attricat nie sprawdza go w DNS. Wdrożenie dla jednej organizacji może pominąć ten krok, tak aby użytkownicy od razu podawali adres e-mail i hasło; zobacz [Jedna organizacja w jednym wdrożeniu](/pl/operate/deployment/#jedna-organizacja-w-jednym-wdrożeniu).

Sesje trwają osiem godzin, a ich odnawianie przez API lub `acli auth renew` nie przedłuży sesji poza 24 godziny od zalogowania. Dwadzieścia nieudanych prób logowania dla tego samego adresu e-mail w ciągu piętnastu minut tymczasowo blokuje kolejne próby z innych przeglądarek we wszystkich obszarach roboczych. Przeglądarka, w której już zalogowano się na to konto, ma własny limit, więc ktoś zgadujący hasło nie zablokuje dostępu jego właścicielowi. **Nie pamiętasz hasła?** wysyła link do resetowania, który działa jednorazowo przez 30 minut. Ze względów bezpieczeństwa formularz resetowania nigdy nie ujawnia, czy dany adres ma konto.

Logować się można hasłem, z opcjonalnym [logowaniem dwuetapowym](#logowanie-dwuetapowe), lub przez [logowanie jednokrotne](#logowanie-jednokrotne). Klucze dostępu nie są jeszcze dostępne. Twój dostawca tożsamości może wymagać własnego uwierzytelniania wieloskładnikowego przy logowaniu jednokrotnym.

## Logowanie dwuetapowe

Każdy, kto loguje się hasłem, może dodać drugi etap w **Profil → Logowanie dwuetapowe**: kod z aplikacji uwierzytelniającej, np. na telefonie. Konfiguracja pokazuje klucz do dodania w aplikacji, a następnie prosi o kod z niej. Pokazuje też dziesięć **kodów odzyskiwania**, z których każdy raz pozwala zalogować się po utracie aplikacji; zapisz je, bo nie zostaną pokazane ponownie. **Nowe kody odzyskiwania** zastępują je, a **Wyłącz** wymaga hasła i kodu.

Właściciele mogą wymagać logowania dwuetapowego od każdego członka logującego się hasłem, w **Zarządzanie → Zarządzanie obszarem roboczym → Logowanie**. Najpierw muszą sami z niego korzystać. Członkowie, którzy go nie skonfigurowali, zostaną o to poproszeni przy następnym otwarciu obszaru roboczego i do tego czasu nie mogą zrobić nic innego. Nie dotyczy to logowania jednokrotnego.

Logowanie dwuetapowe jest dostępne, gdy wdrożenie ustawia sekret `two_step_credential_key`; zobacz [opis konfiguracji](/pl/reference/configuration/). Osoba, która straci zarówno aplikację, jak i kody odzyskiwania, prosi operatora wdrożenia o usunięcie logowania dwuetapowego z jej konta.

## Logowanie jednokrotne

Obszar roboczy może pozwalać na logowanie przez jednego dostawcę tożsamości OpenID Connect, takiego jak Microsoft Entra ID, Okta, Google Workspace lub Keycloak. Wdrożenie wymaga ustawienia `ATTRICAT_WEB_URL` (lub `OIDC_CALLBACK_URL`) i sekretu `identity_provider_credential_key`; zobacz [opis konfiguracji](/pl/reference/configuration/). Skonfiguruj je w **Zarządzanie → Zarządzanie obszarem roboczym → Logowanie**, co wymaga uprawnienia `workspace.manage`:

1. Zarejestruj u dostawcy aplikację używaną tylko przez ten obszar roboczy. Upewnij się, że dostawca udostępnia atrybut `email`.
2. Wpisz adres URL wydawcy, identyfikator klienta, sekret klienta i nazwę przycisku logowania, a następnie zapisz. Sekcja **Logowanie** pokaże wtedy adres przekierowania obszaru roboczego.
3. Dodaj dokładnie ten adres przekierowania do aplikacji, bez symboli wieloznacznych. To ważne dla bezpieczeństwa: współdzielona aplikacja lub symbol wieloznaczny mogą pozwolić innemu obszarowi roboczemu w tym samym wdrożeniu przejąć logowania Twoich członków.
4. Wybierz **Uruchom logowanie testowe**. Potwierdza to, że ustawienia działają, i łączy Twoje konto.
5. Włącz **Pokazuj tego dostawcę na stronie logowania**.
6. Opcjonalnie pozwól logować się hasłem tylko właścicielom, aby mieli dostęp w razie awarii dostawcy.

Zmiana adresu wydawcy lub identyfikatora klienta wyłącza dostawcę i przywraca logowanie hasłem dla wszystkich, dopóki nowe logowanie testowe się nie powiedzie. Połączenie z dostawcą obowiązuje tylko w obszarze roboczym, w którym je utworzono, więc osoba korzystająca z tego samego dostawcy w dwóch obszarach łączy konto w każdym z nich, a dostawca skonfigurowany dla jednego obszaru nie daje dostępu do innego.

Jeśli dostawca przestanie działać, a żaden właściciel nie ma hasła, operator może przywrócić dostęp. Wyłącz dostawcę przez `PATCH /operator/workspaces/{id}/identity-provider`, a następnie poproś o nowy link przez `POST /operator/workspaces/{id}/owner-invitation`. Dopóki właściciel ma hasło lub dostawca jest włączony, to żądanie zwraca `409 workspace_owner_exists`.

### Kto może się zalogować

Logowanie jednokrotne nie tworzy kont samodzielnie. Dostęp uzyskuje się, przyjmując [zaproszenie](#zaproszenia) przez dostawcę, przy czym adres u dostawcy musi być zgodny z zaproszeniem, albo łącząc konto w sekcji **Profil** po zalogowaniu. Sam adres e-mail nigdy nie łączy konta.

### Odbieranie dostępu

Attricat nie otrzymuje informacji o wyłączeniu kogoś u dostawcy. Taka osoba nie rozpocznie nowego logowania, ale istniejąca sesja trwa do ośmiu godzin lub 24 godzin po odnowieniu, a jej osobiste tokeny API nadal działają.

Aby natychmiast zakończyć dostęp, ustaw członka jako **nieaktywnego**. To wylogowuje tę osobę i unieważnia jej tokeny API w tym obszarze roboczym, a ponowna aktywacja ich nie przywraca. Aby odłączyć kogoś od dostawcy bez dezaktywacji, użyj **Odłącz logowanie jednokrotne** w sekcji **Członkowie**.

## Członkowie

Karta **Członkowie** wyświetla wszystkie osoby w obszarze roboczym wraz z przydzielonymi im rolami. Możesz tutaj:

- przydzielać i odbierać role;
- ustawić członka jako **nieaktywnego**, co wylogowuje go i blokuje dostęp bez usuwania jego historii;
- przenieść własność na innego aktywnego członka (tylko właściciele). Tracisz wtedy własną rolę właściciela, więc Attricat prosi o potwierdzenie.

Obszar roboczy zawsze ma co najmniej jednego aktywnego właściciela. Odebranie roli ostatniemu właścicielowi lub ustawienie go jako nieaktywnego kończy się błędem `409 last_workspace_owner`. Zmiany członkostwa i ról wylogowują osobę, której dotyczą, z istniejących sesji.

## Zespoły

Karta **Zespoły** grupuje członków pod wspólną nazwą, na przykład *Jakość* lub *Serwis terenowy*, aby [atrybut użytkownika lub zespołu](/pl/builders/modeling/#przypisz-odpowiedzialność) mógł przypisać pracę całemu zespołowi. Każdy, kto ma `members.manage`, może utworzyć zespół, zmienić jego nazwę i skład albo go usunąć. Kodu zespołu nie można zmienić po utworzeniu.

Rekordy zapisują sam zespół, więc zmiana jego składu nigdy nie zmienia rekordów. Filtry **Przypisane do mnie** w Przeglądarce obejmują rekordy przypisane do Twoich zespołów. Usunięty zespół pozostaje w rekordach, które już go używają, i jest oznaczony jako usunięty, ale nie można go już przypisać. Zespoły nie nadają uprawnień.

## Role

Rola to nazwany zestaw uprawnień. Czterech wbudowanych ról nie można zmieniać:

| Rola | Może |
| --- | --- |
| `owner` | Wszystko, łącznie z przeniesieniem własności. |
| `admin` | Wszystko oprócz własności i cyklu życia obszaru roboczego. |
| `editor` | Odczytywać i zapisywać schematy, rekordy i konteksty; usuwać rekordy; odczytywać stan danych. Nie może publikować schematów ani rekordów ani administrować obszarem roboczym. |
| `viewer` | Odczytywać schematy, rekordy, konteksty i stan danych. |

Utwórz **role niestandardowe** na karcie **Role**, aby przyznać węższy lub inny zestaw uprawnień. Do roli możesz dodać tylko te uprawnienia, które posiadasz. Zduplikuj rolę wbudowaną, aby zacząć od jej uprawnień. Uprawnienia roli niestandardowej możesz później zmienić. Rola musi mieć co najmniej jedno uprawnienie; zapisanie roli bez uprawnień kończy się błędem `422 role_permissions_required`. Wycofując rolę niestandardową, możesz przenieść jej przydziały na rolę zastępczą.

Pełna lista uprawnień znajduje się w [dokumentacji uprawnień](/pl/reference/permissions/).

### Przydziały z zakresem

Przydział roli obowiązuje w jednym zakresie:

| Zakres | Obejmuje |
| --- | --- |
| **Cały obszar roboczy** | Wszystko. |
| **Rodzina schematów** | Jeden schemat i jego rekordy we wszystkich wersjach wraz z ich rekordami składowymi. |
| **Rekord** | Jeden rekord wraz z jego [rekordami składowymi](/pl/reference/blueprint/#rekordy-składowe). |
| **Poddrzewo kontekstu** | Ustawienia jednego kontekstu i kontekstów poniżej niego, ale nie jego kontekstu nadrzędnego ani kontekstów równorzędnych. Nie obejmuje rekordów ani ich wartości. |

Przydział w rodzinie schematów lub w rekordzie obejmuje też odczyt, zmianę i usuwanie rekordów składowych tych rekordów, np. pozycji zamówienia, i kolejno ich rekordów składowych. Tworzenie rekordów, także pozycji, wymaga przydziału w całym obszarze roboczym.

Przydziały sumują się. Osoba z rolą `viewer` w obszarze roboczym i `editor` w poddrzewie kontekstu `PL` może odczytywać wszystko, a także edytować lub usuwać kontekst `PL` i jego konteksty podrzędne oraz robić z nich kanały publikacji. Tworzenie kontekstów wymaga przydziału w całym obszarze roboczym. Przydział w poddrzewie kontekstu nie pozwala odczytywać ani edytować wartości rekordów w tych kontekstach: dostęp do rekordów wynika z przydziałów w obszarze roboczym, rodzinie schematów i rekordzie.

Rolę właściciela można przydzielić tylko w całym obszarze roboczym.

## Zaproszenia

Na karcie **Zaproszenia** zaproś osobę przez e-mail, podając rolę, zakres i datę wygaśnięcia, domyślnie za tydzień. Otrzyma ona jednorazowy link. Osoba, która ma już konto, akceptuje zaproszenie i dołącza, logując się hasłem na stronie zaproszenia, jeśli obszar roboczy dopuszcza hasła, lub przez dostawcę tożsamości; nowa osoba najpierw ustawia hasło.

Możesz też utworzyć użytkownika bezpośrednio i wysłać mu link wdrożeniowy. Ponowne zaproszenie osoby, zanim ustawi hasło, odwołuje jej wcześniejsze oczekujące zaproszenie. Oczekujące zaproszenie możesz w każdej chwili odwołać.

Wiadomości z zaproszeniami i linkami wdrożeniowymi wymagają [skonfigurowanego SMTP](/pl/reference/configuration/#e-mail).

## Nawigacja

Karta **Nawigacja** określa skróty do schematów na pasku bocznym przeglądarki rekordów i na [pulpicie](/pl/guides/explore/#pulpit). Przypnij opublikowane schematy rekordów i opcjonalnie ogranicz każdy skrót do wybranych ról, aby użytkownicy widzieli te części katalogu, nad którymi pracują.

Aby pogrupować skróty, wybierz **Dodaj sekcję**, nazwij ją i przeciągnij do niej skróty za uchwyty. Przeciągaj skróty lub całe sekcje, aby zmienić ich kolejność, albo użyj ich strzałek w górę i w dół; na brzegu sekcji strzałki skrótu przenoszą go do sąsiedniej sekcji. **Dodaj skrót** pyta, który schemat ma otwierać skrót. Skróty spoza sekcji są wyświetlane po sekcjach, w grupie **Skróty**, zarówno tutaj, jak i na pasku bocznym. **Usuń sekcję** zachowuje jej skróty i przenosi je do tej grupy. Pusta sekcja zostaje zapisana i zachowuje swoje miejsce, ale na pasku bocznym pojawi się dopiero wtedy, gdy będzie zawierać widoczny dla użytkownika skrót.

Sekcje na pasku bocznym są początkowo zwinięte i naraz rozwinięta jest tylko jedna: wybranie nazwy sekcji rozwija ją i zwija tę, która była rozwinięta. Przeglądarka zapamiętuje ostatnio rozwiniętą sekcję osobno dla każdego obszaru roboczego, a sekcja po zmianie nazwy jest znowu zwinięta.

Zmiana nawigacji wymaga uprawnienia `workspace_navigation.manage`.

## Kolory znaczników

Karta **Kolory znaczników** nadaje tagom systemowym rekordów kolory, dzięki czemu tagi takie jak *wymaga uwagi* czy *reviewed* wyróżniają się w przeglądarce rekordów i na stronie rekordu. Każdy kolor wybierasz z gotowej listy; każdy ma wariant dla trybu jasnego i ciemnego, więc tagi pozostają czytelne w obu.

Własne tagi Attricat mają domyślny kolor: *wymaga uwagi* jest żółty. Możesz wybrać dla nich inny kolor, a później użyć **Przywróć domyślny**. Pozostałe tagi nie mają koloru, dopóki go nie dodasz: wpisz tag w postaci zapisanej w rekordach, np. `reviewed` lub `my-extension:synced`, i wybierz kolor. Obszar roboczy może nadać kolory najwyżej 200 tagom poza domyślnymi.

Kolory widzi każdy, kto może odczytywać rekordy. Ich zmiana wymaga uprawnienia `tag_colors.manage`; możesz też użyć `acli workspace tag-color set <tag> <kolor>`.

## Wykorzystanie

Karta **Wykorzystanie** pokazuje, ile rekordów ma obszar roboczy i ile miejsca zajmują jego pliki, w porównaniu z limitami ustawionymi przez operatora wdrożenia. Wymaga uprawnienia `usage.read`, które mają właściciele i administratorzy. Obszar roboczy bez limitów pokazuje tylko te wartości; wdrożenia samodzielnie hostowane nie mają limitów, chyba że operator ustawi je przez [API operatora](/pl/reference/api/#api-operatora).

Rekord jest liczony, dopóki istnieje i jest samodzielnym rekordem katalogu. Nie są liczone:

- rekordy będące częścią innego rekordu, np. pozycje zamówienia;
- pozycje ruchów magazynowych, np. pozycje przyjęcia towaru (tworzone przez nie pozycje magazynowe są liczone);
- [dane przykładowe](/pl/builders/solution-packs/#opcjonalne-dane-przykładowe) zainstalowane przez pakiet rozwiązań, dopóki nie usuniesz ich znacznika, aby je zachować;
- usunięte rekordy i historia.

Miejsce na pliki obejmuje każdy przechowywany plik wraz z podglądami i wyodrębnionym tekstem. Usunięty plik przestaje być liczony, gdy jego przechowywane kopie zostaną usunięte, chwilę po usunięciu pliku. Plik, w którym skanowanie wykryło złośliwe oprogramowanie, przestaje być liczony, gdy tylko jego kopie zostaną usunięte.

Właściciele i administratorzy dostają powiadomienie w skrzynce, gdy obszar roboczy osiągnie 80% limitu i ponownie przy 100%, a dopóki tak pozostaje, widzą komunikat u góry aplikacji.

Gdy wykorzystanie po raz pierwszy przekroczy limit, przez 30 dni obszar roboczy może wykorzystać do 10% więcej. Potem, lub gdy ten zapas się wyczerpie, nikt nie może tworzyć nowych rekordów (ani przesyłać plików, w przypadku limitu miejsca), dopóki wykorzystanie nie spadnie poniżej limitu albo operator go nie podniesie. Edytowanie, eksportowanie i usuwanie zawsze działają, więc usunięcie niepotrzebnych rekordów zwalnia miejsce.


**Profil → Konto** pokazuje, jak widzą Cię inne osoby w obszarze roboczym.

- **Zmień nazwę wyświetlaną** ustawia nazwę widoczną na liście członków, w dzienniku audytu i w historii rekordu. Musi mieć od 2 do 64 znaków, zawierać tylko litery, cyfry i spacje oraz nie może zaczynać się ani kończyć spacją. Nazwa wyświetlana jest wspólna dla wszystkich Twoich obszarów roboczych.
- **Prześlij zdjęcie** ustawia awatar z obrazu PNG lub JPEG o rozmiarze do 10 MB. Obraz jest przycinany do wyśrodkowanego kwadratu, zmniejszany i umieszczany na białym tle, więc pojawia się po chwili. **Zmień zdjęcie** zastępuje go, a **Usuń zdjęcie** przywraca inicjały.

Zdjęcie należy do bieżącego obszaru roboczego: ustaw je w każdym obszarze, z którego korzystasz. Widzą je wszyscy członkowie obszaru, ale udostępniana jest tylko zmniejszona wersja. Przesłany oryginalny plik nigdy nie jest nikomu pokazywany.

### Zmiana hasła

**Profil → Hasło → Zmień hasło** prosi o obecne hasło i nowe, które musi spełniać te same zasady co przy resetowaniu. Wszystkie inne przeglądarki zalogowane na Twoje konto zostają wylogowane, a ta pozostaje zalogowana. Osobiste tokeny API nadal działają; te, którym już nie ufasz, unieważnij w **Profil → Osobiste tokeny API**. Attricat wysyła Ci e-mail o zmianie hasła, dzięki czemu od razu zauważysz nieautoryzowaną zmianę.

Błędne obecne hasła wliczają się do tego samego limitu co nieudane logowania. Sekcja nie jest widoczna, jeśli logujesz się wyłącznie przez [logowanie jednokrotne](#logowanie-jednokrotne) albo obszar roboczy pozwala używać hasła tylko właścicielom, a Ty nim nie jesteś.

### Usuwanie konta

**Profil → Usuń konto** usuwa Twoje konto ze wszystkich obszarów roboczych, do których należysz. Prosi o hasło, a jeśli logujesz się wyłącznie przez [logowanie jednokrotne](#logowanie-jednokrotne), o Twój adres e-mail. Tej operacji nie można cofnąć.

- Następuje wylogowanie ze wszystkich przeglądarek. Hasło, logowanie dwuetapowe, powiązania z logowaniem jednokrotnym i osobiste tokeny API przestają działać.
- Twoja nazwa, adres e-mail, awatar, preferencje, powiadomienia i prywatne zapisane wyszukiwania zostają usunięte. Oczekujące zaproszenia na Twój adres zostają wycofane.
- Rekordy, komentarze i inne efekty Twojej pracy pozostają w swoich obszarach roboczych, oznaczone jako wykonane przez **Usuniętego użytkownika**. Pozostają też wpisy dziennika audytu o Twoich działaniach oraz wszystko, co inni napisali o Tobie.

Nie możesz usunąć konta, dopóki jesteś jedynym właścicielem obszaru roboczego. Najpierw przekaż własność innemu członkowi albo poproś osobę, która prowadzi Twoją instalację Attricat, o usunięcie obszaru roboczego. Jeśli Twoje konto należy do kilku obszarów roboczych, a zalogowano Cię przez logowanie jednokrotne, zaloguj się hasłem, aby je usunąć.

Jeśli Twoja instalacja Attricat rozlicza obszary robocze, w menu konta są **Rozliczenia**, prowadzone osobno od Twojego konta. Nie możesz usunąć konta, dopóki jesteś kontaktem rozliczeniowym obszaru roboczego, bo jego subskrypcja nadal by Cię obciążała. W **Rozliczeniach** przekaż rozliczenia innej osobie albo zamknij konto rozliczeniowe, co usuwa obszar roboczy. Jeśli jesteś też jedynym właścicielem obszaru roboczego, a ma on działać dalej, przed usunięciem konta przekaż zarówno własność, jak i rozliczenia.

Twój adres e-mail jest potem znowu wolny. Osoba zaproszona później na ten adres dostaje nowe konto, które nie ma nic wspólnego ze starym.

Jeśli nie możesz się już zalogować, zwróć się do osoby, która prowadzi Twoją instalację Attricat. Może ona usunąć konto poleceniem `acli operator account erase <email>` albo przez [API operatora](/pl/reference/api/#api-operatora). Dotyczy to także kontaktu rozliczeniowego; odpowiedź wskazuje wtedy obszary robocze, których rozliczenia trzeba jeszcze uporządkować. Administratorzy obszaru roboczego nie mogą usunąć konta, bo może ono należeć do innych obszarów roboczych; zamiast tego dezaktywują członka w sekcji **Członkowie**.

## Osobiste tokeny API

Skrypty, CLI i integracje uwierzytelniają się osobistymi tokenami API. Utwórz token w **Profil → Osobiste tokeny API** albo poleceniem `acli token create`.

- Token ma etykietę, opcjonalną datę wygaśnięcia i jawną listę uprawnień. Nigdy nie może zrobić więcej niż jego właściciel: jeśli właściciel straci uprawnienie, token również je traci.
- Sekret tokenu zaczyna się od `cat_pat_` i jest wyświetlany tylko raz. Przechowuj go w menedżerze sekretów.
- Wysyłaj go jako `Authorization: Bearer cat_pat_…`. To token wyznacza obszar roboczy; żaden nagłówek ani parametr go nie wybiera.
- Token może utworzyć inny token tylko z częścią własnych uprawnień. Jeśli token tworzący wygasa, nowy musi wygasnąć nie później.
- Odwołuj tokeny, których już nie potrzebujesz. Odwołanie tokenu odwołuje też wszystkie tokeny, które utworzył, oraz tokeny utworzone przez nie. Lista tokenów pokazuje, kiedy każdy z nich był ostatnio użyty, z dokładnością do minuty.
- Szablon **Dostęp serwisowy**, do przekazania tokenu osobie diagnozującej problem, zaznacza wszystkie uprawnienia, które możesz nadać, poza zarządzaniem tokenami, członkami, rolami, logowaniem, rozszerzeniami i pakietami rozwiązań, więc jego posiadacz nie zachowa dostępu po odwołaniu tokenu. Ustawia wygaśnięcie za tydzień, które możesz zmienić.

Tworzenie tokenów wymaga uprawnienia `tokens.manage`.

## Blokady retencji

Blokada retencji przechowuje dokładną zawartość pliku w magazynie do określonej daty. Dopóki plik ma choć jedną aktywną blokadę, Attricat nigdy go nie usuwa, nawet jeśli żaden rekord już się do niego nie odwołuje.

Blokady pochodzą z dwóch źródeł:

- **Statusy rekordów.** Status w schemacie z `retention_days` zakłada blokadę na pliki rekordu, gdy ten przechodzi do tego statusu, np. gdy dokument zostaje wydany. Zobacz [Zachowuj wydane pliki](/pl/builders/validation/#zachowuj-wydane-pliki). Takich blokad nie można zwolnić przed terminem.
- **Blokady jawne**, np. blokada na potrzeby postępowania prawnego. Osoby z uprawnieniem `files.hold` (domyślnie właściciele i administratorzy) mogą założyć ją na plik na określoną liczbę dni, podając powód, i zwolnić ją przed terminem.

Strona rekordu wyświetla blokady jego plików i datę ich wygaśnięcia. Zakładanie i zwalnianie blokad jest zapisywane w dzienniku audytu.

```sh
curl -X POST "$ATTRICAT_API_URL/files/<file-id>/retention-holds" \
  -H "Authorization: Bearer $ATTRICAT_TOKEN" -H 'Content-Type: application/json' \
  -d '{"days": 365, "reason": "Litigation hold 2026-14"}'
```

## Eksport obszaru roboczego

Właściciele obszaru roboczego mogą pobrać wszystko, co on przechowuje, w jednym archiwum ZIP w **Zarządzanie obszarem roboczym → Eksport**: każdy schemat i jego rewizje, każdy rekord ze wszystkimi wartościami we wszystkich kontekstach, relacje, komentarze, historię wartości, zmiany statusów, zapisane widoki, konteksty, stan publikacji, członków i role oraz oryginał każdego zapisanego pliku. Rekordy są plikami JSON Lines, w otwartym formacie, który mogą odczytać inne systemy. Attricat nie importuje całego archiwum; aby przenieść rekordy między obszarami roboczymi, [wyeksportuj je do CSV](/pl/guides/csv-import-export/) i zaimportuj ten plik. Układ archiwum opisuje jego plik `README.md`.

Eksport działa w tle, a w tym czasie można dalej pracować; strona pokazuje jego postęp. Naraz działa tylko jeden eksport. Gotowe archiwum można pobierać domyślnie przez 7 dni (ustawienie wdrożenia `WORKSPACE_EXPORT_RETENTION_DAYS`), a potem jest usuwane. Rozpoczęcie i pobranie eksportu są zapisywane w dzienniku audytu.

Osoba prowadząca wdrożenie może też wyeksportować dowolny obszar roboczy przez [API operatora](/pl/reference/api/#api-operatora), także zawieszony: w ten sposób przekazuje się dane obszaru roboczego po jego zamknięciu.

## Zawieszanie i usuwanie obszaru roboczego

We wdrożeniu z wieloma obszarami roboczymi osoba, która je prowadzi, może zawiesić, wznowić i usunąć obszar roboczy przez [API operatora](/pl/reference/api/#api-operatora). Z wnętrza obszaru roboczego nie da się tego zrobić.

**Zawieszenie** zachowuje wszystko, ale nikt nie może korzystać z obszaru roboczego. Członkowie, którzy otworzą Attricat, zobaczą, że obszar roboczy jest zawieszony, i mogą się tylko wylogować. Logowanie, osobiste tokeny API, logowania `acli`, webhooki i linki rozszerzeń są odrzucane z `403 workspace_suspended`. Reguły, przepływy pracy, uruchomienia agenta, operacje i harmonogramy rozszerzeń, zadania konektorów, dostarczanie zdarzeń i przetwarzanie plików zostają wstrzymane; praca, która już trwa, najpierw się kończy. Porządki, które tylko usuwają wygasłe dane, działają dalej, podobnie jak eksporty, które w czasie zawieszenia może rozpocząć i pobrać tylko operator. **Wznowienie** przywraca działanie wszystkiego, a wstrzymana praca jest kontynuowana tam, gdzie się zatrzymała.

**Usunięcie** wymaga dwóch kroków: najpierw zawieś obszar roboczy, potem go usuń. Obszaru roboczego, od którego wdrożenie się zaczęło, nie można usunąć. Attricat usuwa wtedy w tle każdy rekord, schemat, plik, rozszerzenie, ustawienie i wpis dziennika obszaru roboczego oraz zapisane pliki i artefakty, które wskazują. Usuwanie przetrwa ponowne uruchomienie i przeczeka niedostępność magazynu obiektów, a API operatora pokazuje jego postęp. Zostaje tylko zapis, że obszar roboczy istniał, kiedy został usunięty i że usunął go operator, a jego identyfikatora nie można użyć ponownie.

Konta są wspólne dla obszarów roboczych. Konto zostaje usunięte razem z obszarem roboczym tylko wtedy, gdy jego właściciel nie należy do żadnego innego obszaru roboczego i nie ma oczekującego zaproszenia do innego. Pozostali zachowują konta i tracą tylko członkostwo w usuniętym obszarze roboczym. Każdy może też [usunąć własne konto](#usuwanie-konta).

## Dziennik audytu

**Zarządzanie → Aktywność / dziennik audytu** wyświetla każdą udaną zmianę w obszarze roboczym: kto ją wykonał (osoba, token lub agent), co się zmieniło, kiedy oraz identyfikator żądania. Filtruj według czasu, wykonawcy, kategorii działania, typu obiektu lub tego, czy zmianę wprowadziła osoba, czy agent.

Wpisy audytu nigdy nie zawierają haseł, tokenów ani sekretów. Zmiany wprowadzone przez agenta pokazują wykonanie agenta, narzędzie i osobę, która je zatwierdziła. Nieudane lub odrzucone żądania nie są rejestrowane, ponieważ niczego nie zmieniły.

Odczyt dziennika audytu wymaga uprawnienia `audit.read`.

```sh
acli audit list --executor-type agent --occurred-after 2026-03-01T00:00:00Z
```

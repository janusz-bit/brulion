//! Milestone 6A editor services backed by `brulion-spell`, `brulion-writing`, and
//! `brulion-app-editor`:
//! - Spellchecking & per-notebook personal dictionary persisted in `.brulion/dictionary.txt`
//! - Writing assistant presets and word-by-word diff (`brulion-writing`)
//! - Smart input rules evaluation (`brulion-app-editor::inputrules`)
//! - Cross-vault block reference (`((`) and heading/alias (`[[Page#Heading]]`) lookups

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::sync::LazyLock;

use brulion_app_editor::inputrules::{InputRule, input_rule_hit, source_input_rule_protected};
use brulion_index::VaultIndex;
use brulion_markdown::{BlockDocument, BlockKind};
use brulion_spell::{
    SpellBackend, SpellChecker, edit_distance, find_words, matches_word_list, normalized_word,
    resolve_languages,
};
use brulion_vault::{ChangeSource, Vault};
use brulion_writing::{
    ChangeKind, MAX_CONTEXT, MAX_TEXT, diff as writing_word_diff, preset_instruction, presets,
};

use crate::protocol::{
    EditorBlockRefDto, EditorBlocksParams, EditorBlocksResult, EditorHeadingRefDto,
    EditorHeadingsParams, EditorHeadingsResult, EditorInputRuleParams, EditorInputRuleResult,
    RpcError, SpellCheckParams, SpellCheckResult, SpellConfigResult, SpellMarkDto,
    SpellSetConfigParams, UiLanguage, WritingDiffChangeDto, WritingDiffParams, WritingDiffResult,
    WritingPresetDto, WritingPresetsResult,
};
use crate::utf16::{byte_to_utf16_offset, utf16_to_byte_offset};

const DICTIONARY_REL_PATH: &str = ".brulion/dictionary.txt";

/// Common built-in vocabulary for EN, PL, and DE so spellchecking provides real misspelling
/// detection and edit-distance suggestions in pure Rust (including WASM and tests) even when
/// system Hunspell dictionaries are not installed.
const BUILTIN_EN_WORDS: &str = concat!(
    "a able about above abroad absence absent absolute abstract academic accept access accident ",
    "account accurate achieve acid across act action active activity actor actual adapt add ",
    "addition additional address adequate adjust admin administration admit adopt adult advance ",
    "advantage adventure advertise advice advise affair affect afford afraid after afternoon ",
    "again against age agency agenda agent ago agree agreement ahead aid aim air aircraft airline ",
    "airport alarm album alcohol alert algorithm alias align alignment alive all allocate allow ",
    "almost alone along already also alter alternative although always am amateur amaze amazing ",
    "ambient among amount amplify an analog analysis analyze anchor ancient and android angle ",
    "angry animal animate animation ankle announce annual another answer ant any anyone anything ",
    "anyway anywhere apart apartment api apology app apparent appeal appear appearance apple ",
    "application apply appoint appreciate approach appropriate approval approve april arbitrary ",
    "arc architecture archive are area argue argument arise arm army around arrange arrangement ",
    "array arrival arrive arrow art article artificial artist as ash aside ask asleep aspect ",
    "assemble assembly assert assess asset assign assignment assist assistant associate assume ",
    "assumption assure at athlete atlas atmosphere atom atomic attach attachment attack attempt ",
    "attend attention attitude attorney attract attractive attribute audio audit august aunt ",
    "author authority auto automatic autumn available average avoid awake award aware awareness ",
    "away awesome awful axis baby back backend background backlink backup backward badge bag ",
    "balance ball balloon ban band bank banner bar bare bargain bark barn barrel barrier base ",
    "baseline basic basis basket bath bathroom battery battle bay be beach beam bean bear beard ",
    "beat beautiful beauty became because become bed bedroom bee beef been beer before began ",
    "begin behalf behave behavior behind being belief believe bell belong below belt bench bend ",
    "beneath benefit beside best bet better between beyond bias bicycle bid big bike bill bin ",
    "binary bind bio biography biology bird birth birthday bit bite bitter black blade blame ",
    "blank blanket blast blend bless blind blink block blog blood bloom blossom blow blue blur ",
    "board boat body boil bold bolt bomb bond bone bonus book bookmark boolean boom boost boot ",
    "border bore boring born borrow boss both bother bottle bottom bought bounce bound boundary ",
    "bow bowl box boy bracket brain brake branch brand brave bread break breakfast breast breath ",
    "breathe breed breeze brick bridge brief bright brilliant bring broad broadcast broke broken ",
    "bronze brook broom brother brought brown browse browser brulion brush bubble bucket budget ",
    "buffer bug build builder bulb bulk bull bullet bump bunch bundle burden bureau burn burst ",
    "bury bus bush business busy but butter button buy buyer buzz by byte cabin cabinet cable ",
    "cache cafe cage cake calculate calculation calendar call callback callout calm came camera ",
    "camp campaign can cancel cancer candidate candle candy canvas cap capability capable ",
    "capacity cape capital captain capture car carbon card care career careful careless cargo ",
    "carpet carry cart case cash cast castle cat catalog catch category cater cause caution cave ",
    "cease ceiling celebrate cell cellar cement center central century ceramic cereal ceremony ",
    "certain chain chair chairman chalk challenge chamber champion chance change channel chaos ",
    "chapter character charge charity charm chart chase chat cheap cheat check checkbox checklist ",
    "checkout cheek cheer cheese chef chemical chemistry chest chew chicken chief child children ",
    "chill chimney chin chip choice choir choose chop chord chorus chose chosen chrome chronic ",
    "chunk church circle circuit circular circulate cite citizen city civic civil claim clamp ",
    "clap clarify clarity class classic classify clause clay clean clear clerk clever cli click ",
    "client cliff climate climb clinic clip clipboard cloak clock clockwise clone close closet ",
    "cloth clothes cloud club clue cluster coach coal coast coat code codeblock codec coffee coil ",
    "coin cold collaborate collapse collar colleague collect collection collective collector ",
    "college collision color column comb combat combine come comedy comfort comic command comment ",
    "commerce commercial commit committee common communicate community compact company compare ",
    "comparison compass compatible compel compensate compete competition compile complain ",
    "complaint complete complex compliance component compose composition compound comprehensive ",
    "compress comprise compromise compute computer conceal concentrate concept concern concert ",
    "conclude conclusion concrete condemn condition conduct cone conference confess confidence ",
    "confident config configure confirm conflict conform confront confuse confusion connect ",
    "connection conscious consensus consent consequence conserve consider consist consistent ",
    "console constant constitute construct consult consume consumer contact contain container ",
    "contemporary content contest context continent continue continuous contract contrast ",
    "contribute control controversy convenience convenient convention converge conversation ",
    "convert convey convince cook cookie cool cooperate coordinate cop cope copy copyright coral ",
    "cord core corn corner corporate correct correspond corridor cost costume cottage cotton ",
    "couch cough could council counsel count counter country county couple courage course court ",
    "cousin cover cow crack craft cram crane crash crate crawl crazy cream create creation creative ",
    "creator creature credit creek creep crew cricket crime criminal crisis crisp criteria critic ",
    "critical criticism crop cross crowd crown crucial crude cruel cruise crumb crush crust cry ",
    "crystal css csv cube cue cuff culture cup cupboard curb cure curiosity curious curl currency ",
    "current curriculum curry cursor curtain curve cushion custom customer customize cut cute ",
    "cycle dad daily dairy dam damage damp dance danger dangerous dare dark data database date ",
    "daughter dawn day dead deadline deaf deal dealer dear death debate debt decade decay ",
    "december decent decide decision deck declare decline decode decorate decrease dedicate deep ",
    "deer default defeat defend defense define definite definition degree delay delegate delete ",
    "deliberate delicate delight deliver delivery delta demand demo democracy demonstrate denial ",
    "dense density dent dental deny depart department depend dependency dependent depict deploy ",
    "deposit depress depth deputy derive descend describe description desert deserve design ",
    "designate desire desk desktop desperate despite dessert destination destroy detail detect ",
    "determine develop device devil devise devote diagram dial dialect dialog dialogue diamond ",
    "diary dice dict dictionary did didn't die diet differ difference different difficult ",
    "difficulty dig digest digit digital dignity dilemma dim dimension dine dinner dip direct ",
    "direction directory dirt dirty disable disagree disappear disappoint disaster disc discard ",
    "discipline disclose discount discover discovery discuss discussion disease dish disk dismiss ",
    "disorder dispatch display dispose dispute distance distant distinct distinguish distort ",
    "distract distribute district disturb dive diverse divide divine division divorce do doc dock ",
    "doctor document does doesn't dog doll dollar domain dome domestic dominant dominate don't ",
    "donate done donor door dose dot double doubt dough down download draft drag drain drama ",
    "dramatic draw drawer drawing dread dream dress drift drill drink drip drive driver drop ",
    "drown drug drum dry dual duck due dull dumb dump duration during dust duty dwell dynamic ",
    "each eager ear early earn earth ease east easy eat echo ecology economic economy edge edit ",
    "edition editor educate education effect effective efficiency efficient effort egg eight ",
    "either elaborate elbow elder elect election electric electronic elegant element elephant ",
    "elevate elevator eleven eligible eliminate elite else elsewhere email embed embrace emerge ",
    "emergency emotion emphasis emphasize empire employ employee employer empty enable enclose ",
    "encode encounter encourage end endeavor endless endorse endure enemy energy enforce engage ",
    "engine engineer english enhance enjoy enormous enough ensure enter enterprise entertain ",
    "enthusiasm entire entity entrance entry envelope environment envy episode equal equation ",
    "equip equipment equivalent era erase erect error escape especially essay essence essential ",
    "establish estate estimate etc eternal ethics ethnic euro europe evaluate even evening event ",
    "eventual ever every everybody everyday everyone everything everywhere evidence evil evolve ",
    "exact exam examine example excalidraw exceed excel excellent except exception excess ",
    "exchange excite exclude exclusive excuse execute executive exercise exhaust exhibit exist ",
    "existence exit expand expect expense expensive experience experiment expert explain explicit ",
    "explode explore export expose express extend extension extensive extent external extra ",
    "extract extraordinary extreme eye fabric face facility fact factor factory faculty fade fail ",
    "failure faint fair faith fake fall false fame familiar family famous fan fancy fantastic far ",
    "fare farm farmer fashion fast fat fatal fate father fault favor favorite fear feast feat ",
    "feature february federal fee feed feedback feel feet fellow female fence ferry festival ",
    "fetch fever few fiber fiction field fierce fifteen fifth fifty fight figure file fill film ",
    "filter final finance financial find fine finger finish finite fire firm first fiscal fish ",
    "fist fit five fix fixture flag flame flash flashcard flat flavor flaw flee fleet flesh flex ",
    "flexible flight flip float flock flood floor flour flow flower fluent fluid flush fly foam ",
    "focus fog fold folder folk follow fond font food fool foot football for forbid force ",
    "forecast forehead foreign forest forever forget forgive fork form formal format former ",
    "formula forth fortunate fortune forty forum forward fossil foster found foundation founder ",
    "fountain four fourth fox fraction fragile fragment frame framework frank fraud free freedom ",
    "freeze freight french frequent fresh friction friday fridge friend friendly friendship ",
    "fright frog from front frontmatter frost frown frozen fruit frustrate fry fsrs fuel fulfill ",
    "full fun function fund fundamental funeral funny fur furnace furniture further fury fuse ",
    "fusion future gadget gain galaxy gallery gallon gamble game gang gap garage garbage garden ",
    "garlic gas gasp gate gather gauge gaze gear gem gender gene general generate generation ",
    "generous genius genre gentle genuine geography geometry german gesture get ghost giant gift ",
    "ginger girl give glad glance glare glass gleam glide glimpse glitter global globe gloom ",
    "glory glove glow glue go goal goat god gold golden golf gone good goodbye goods goose ",
    "gorgeous gospel gossip got govern government governor grab grace grade gradual graduate ",
    "grain gram grammar grand grant grape graph graphic grasp grass grateful grave gravity gray ",
    "great greed green greet grey grid grief grill grim grin grind grip grocery groom groove ",
    "gross ground group grow growth guarantee guard guess guest guidance guide guild guilt guilty ",
    "guitar gulf gum gun guy gym habit hacker had hadn't hail hair half hall halt ham hammer hand ",
    "handful handle handsome hang happen happy harbor hard hardly hardware harm harmony harness ",
    "harsh harvest has hasn't haste hat hatch hate haul have haven't hawk hay hazard he head ",
    "heading headline headquarters heal health healthy heap hear heart heat heaven heavy hedge ",
    "heel height heir held helicopter hell hello helmet help hemisphere hen hence her herb herd ",
    "here heritage hero hesitate hey hi hidden hide hierarchy high highlight highway hike hill ",
    "him himself hint hip hire his history hit hive hobby hockey hold holder hole holiday hollow ",
    "holy home homework honest honey honor hood hook hop hope horizon horizontal horn horror ",
    "horse hospital host hostage hostile hot hotel hotkey hour house hover how however html hub ",
    "hug huge human humble humor hundred hung hunger hungry hunt hurry hurt husband hut hybrid ",
    "hydrogen hygiene hymn hyphen i i'd i'll i'm i've ice icon idea ideal ideas identical ",
    "identify identity idiom idle if ignore ill illegal illness illustrate image imagine imitate ",
    "immediate immense immune impact impair impart impatient implement implication imply import ",
    "importance important impose impossible impress impression impressive improve impulse in ",
    "incentive inch incident include income incorporate increase incredible indeed indent index ",
    "indexeddb indicate individual indoor induce industry inevitable infant infect infer infinite ",
    "inflation influence info inform information infra infrastructure ingredient inhabit inherit ",
    "initial inject injure injury ink inline inner innocent innovate input inquire inquiry insect ",
    "insert inside insight insist inspect inspire install instance instant instead instinct ",
    "institute instruct instrument insult insurance intact integer integrate integrity intellect ",
    "intelligence intelligent intend intense intent interact interest interface interior ",
    "intermediate internal international internet interpret interrupt interval intervene ",
    "interview intimate into intro introduce intuition invade invalid invent inventory invest ",
    "investigate invite invoke involve inward ios iron irony irregular is island isolate issue it ",
    "italic item iterate its itself jacket jail jam january jar jaw jazz jealous jeans jelly jet ",
    "jewel job join joint joke journal journey joy json judge judgment juice july jump june ",
    "jungle junior junk jury just justice justify keen keep keeper kernel kettle key keyboard ",
    "keypad keyword kick kid kidney kill kilo kind king kingdom kiss kit kitchen kite knee kneel ",
    "knew knife knight knit knob knock knot know knowledge known lab label labor laboratory lace ",
    "lack ladder lady lag lake lamb lamp land landscape lane language lap laptop large laser last ",
    "late later latest latin latter laugh launch laundry lava law lawn lawsuit lawyer lay layer ",
    "layout lazy lead leader leaf league leak lean leap learn lease least leather leave lecture ",
    "led ledge left leg legacy legal legend legislation legitimate leisure lemon lend length lens ",
    "less lesson let let's letter level lever levy liable liberal liberty library license lick ",
    "lid lie life lift light like likely limb lime limit line linear linen liner linger link ",
    "linux lion lip liquid list listen liter literal literature little live liver load loaf loan ",
    "lobby local localhost locally locate location lock lodge log logic login logo logseq lonely ",
    "long look loop loose loot lord lose loss lost lot loud lounge love lovely lover low lower ",
    "loyal luck lucky luggage lumber lump lunch lung luxury lyric machine macos macro mad made ",
    "magazine magic magnet maid mail main maintain maintenance major majority make maker male ",
    "mall mammal man manage manager mandate manifest manipulate manner manual manufacture many ",
    "map maple marble march margin marine mark markdown market marriage marry marsh mask mass ",
    "massive master mat match mate material math matrix matter mature maximum may maybe mayor me ",
    "meadow meal mean meantime meanwhile measure meat mechanic mechanism medal media medical ",
    "medicine medium meet meeting melody melt member memo memory men mend mental mention menu ",
    "merchant mercy mere merge merit merry mesh mess message metadata metal meter method metric ",
    "metro micro middle midnight might migrate mild mile military milk mill million mimic mind ",
    "mine mineral minimal minimum minister minor minority mint minus minute miracle mirror misery ",
    "miss missile mission mist mistake mix mixture mobile mode model moderate modern modest ",
    "modify module moist mold molecule moment monday money monitor monkey monster month monthly ",
    "mood moon moral more moreover morning mortal mortgage mosaic mosquito most mother motion ",
    "motivate motive motor mount mountain mouse mouth move movement movie much mud mug multi ",
    "multiple multiply municipal murder muscle museum mushroom music must mustn't mutual my ",
    "myself mystery myth nail naive naked name nap narrative narrow nasty nation national native ",
    "natural nature naval navigate navy near neat necessary neck need needle negative neglect ",
    "negotiate neighbor neither neon nephew nerve nervous nest net network neutral never ",
    "nevertheless new news newsletter next nice nick night nine no noble nocny node noise noisy ",
    "nominal nominate none nonetheless noon nor norm normal north nose not notable note notebook ",
    "notes nothing notice notify notion noun novel november now nowhere nuclear nude nuisance ",
    "number numeric numerous nurse nut nylon oak oar oath obey object objective obligation oblige ",
    "observe obsidian obstacle obtain obvious occasion occupy occur ocean october odd odds of off ",
    "offend offense offer office officer official offline offset often oil ok okay old olive omit ",
    "on once one ongoing onion online only onto open opera operate opfs opinion opponent ",
    "opportunity oppose opposite opt optic optical option or oral orange orbit orchard order ",
    "ordinary organ organic organism organize orient origin original ornament orphan other ",
    "otherwise ought our ourselves out outcome outdoor outer outfit outlet outline outliner ",
    "output outrage outside oval oven over overall overcome overflow overhead overlap overlook ",
    "overnight override oversee overtake overview owe owl own owner oxygen pace pack package ",
    "packet pad paddle page pages paid pain paint pair palace pale palm pan panel panic pants ",
    "paper papier parade paragraph parallel parcel pardon parent park parliament part partial ",
    "participate particle particular partner party pass passage passenger passion passive ",
    "passport past pasta paste pat patch patent path patience patient patrol pattern pause pave ",
    "paw pay payload payment pdf peace peach peak peanut pear peasant pebble peculiar pedal peek ",
    "peel peer pen penalty pencil pending penetrate penguin penny people pepper per perceive ",
    "percent percentage perception perfect perform perfume perhaps period periodic permanent ",
    "permission permit persist persistence person personal personality perspective persuade pest ",
    "pet petition petrol phantom phase phenomenon philosophy phone photo phrase physical piano ",
    "pick picnic picture pie piece pier pierce pig pigeon pile pill pillow pilot pin pinch pine ",
    "pink pioneer pipe pistol pit pitch pity pixel pizza place plain plan plane planet plank ",
    "planning plant plastic plate platform play player plaza plea plead pleasant please pleasure ",
    "pledge plenty plot plow plug plugin plum plumb plump plunge plural plus pocket pod poem poet ",
    "poetry point poison poke pole police policy polish polite political politics poll pollute ",
    "polo polygon pond pony pool poor pop popular populate porch pork port portable portal ",
    "portion portrait pose position positive possess possible post poster pot potato potential ",
    "pottery pouch poultry pound pour poverty powder power practical practice praise pray prayer ",
    "preach precede precious precise predict prefer preference prefix pregnant prejudice ",
    "preliminary premier premise premium prepare prescribe presence present preserve president ",
    "press pressure presumably presume pretend pretty prevail prevent preview previous prey price ",
    "pride priest primary prime primitive prince princess principal principle print prior ",
    "priority prison privacy private privilege prize pro probable probe problem proceed process ",
    "proclaim produce product profession profile profit program progress project projects prolong ",
    "promise promote prompt prone proof proper property proportion proposal propose prospect ",
    "protect protein protest protocol proud prove provide province provision provoke proxy ",
    "prudent prune pub public publish pudding puddle pull pulp pulse pump pumpkin punch punctual ",
    "punish pupil puppy purchase pure purple purpose purse pursue push put puzzle pyramid qr ",
    "qualify quality quantity quarter quartz queen query quest question queue quick quiet quilt ",
    "quit quite quiz quote rabbit race rack radar radial radio radius rage raid rail rain rainbow ",
    "raise rake rally ram ramp ran ranch random range rank rapid rare rash rat rate rather ratio ",
    "rational raw ray razor reach react reaction read reader reading ready real realize realm ",
    "reap rear reason rebel rebuild recall receipt receive recent reception recipe recipient ",
    "reckon recognize recommend record recover recruit rectangle recur recycle red redeem redo ",
    "reduce refer reference refine reflect reform refresh refuge refund refuse regard regime ",
    "region register regret regular regulate reign reinforce reject relate relation relative ",
    "relax release relevant reliable relief relieve religion reload rely remain remark remedy ",
    "remember remind reminder reminders remote remove rename render renew rent repair repeat ",
    "replace reply report represent republic request require rescue research resemble reserve ",
    "reset reside resident resign resist resolve resort resource respect respond response ",
    "responsibility responsible rest restaurant restore restrain restrict result resume resync ",
    "retail retain retire retreat retrieve return reveal revenge revenue reverse review revise ",
    "revive revolt reward rewrite rhythm rib ribbon rice rich rid riddle ride ridge rifle right ",
    "rigid rim ring rinse riot rip ripe rise risk ritual rival river road roar roast rob robe ",
    "robot robust rock rocket rod rode role roll roman romantic roof room root rope rose rot ",
    "rotate rotten rough round route routine row royal rpc rub rubber rubbish ruby rude rug ruin ",
    "rule ruler rumor run runner rural rush rust sack sacred sad saddle safe safety said sail ",
    "saint sake salad salary sale salmon salon salt salute same sample sanction sand sandwich ",
    "sane sang sank sap satellite satisfy sauce saucer sausage save say scale scan scandal scar ",
    "scarce scare scarf scatter scene scent schedule scheme scholar school science scientific ",
    "scissors scope score scorn scout scramble scrap scrape scratch scream screen screw script ",
    "scroll scrub sea seal seam search season seat second secret secretary section sector secure ",
    "security see seed seek seem seen segment seize seldom select self sell senate send senior ",
    "sense sensitive sentence separate september sequence serene serial series serious servant ",
    "serve server service session set setting settings settle seven several severe sew sex shade ",
    "shadow shaft shake shall shallow shame shape share shark sharp shatter shave she shed sheep ",
    "sheer sheet shelf shell shelter shepherd shield shift shine shiny ship shirt shiver shock ",
    "shoe shook shoot shop shore short shortcut shorter shot should shoulder shouldn't shout ",
    "shove show shower shrank shred shrimp shrink shrub shrug shut shuttle shy sibling sick side ",
    "siege sigh sight sign signal signature significant silence silent silk silly silver similar ",
    "simple simplify simulate simultaneous sin since sincere sing singer single sink sip sir ",
    "sister sit site situate six size skate skeleton sketch ski skill skim skin skip skirt skull ",
    "sky slab slack slam slap slash slate slave sled sleep sleeve slice slick slide slight slim ",
    "slip slipper slit slope slot slow slug slump small smart smash smell smile smoke smooth ",
    "snack snail snake snap snapshot snare snatch sneak sneeze sniff snippet snow snug so soak ",
    "soap soar sob soccer social society sock socket soda sofa soft software soil solar sold ",
    "soldier sole solid solo solution solve some somebody somehow someone something sometime ",
    "sometimes somewhat somewhere son song soon soothe sore sorrow sorry sort soul sound soup ",
    "sour source south space spade span spare spark sparkle sparrow spatial spawn speak speaker ",
    "spear special species specific specify specimen spectacle spectrum speech speed spell ",
    "spelling spend spent sphere spice spider spike spill spin spine spiral spirit spit spite ",
    "splash split spoil spoke spoken sponsor spoon sport spot spouse spray spread spring sprinkle ",
    "sprint sprout spur spy squad square squash squat squeeze squid stable stack stadium staff ",
    "stage stagger stain stair stake stale stalk stall stamp stand standard staple star stare ",
    "stark start starter starve state statement static station statistics statue status stay ",
    "steady steak steal steam steel steep steer stem step stereo stern stew stick sticky stiff ",
    "still sting stink stir stitch stock stomach stone stood stool stoop stop storage store storm ",
    "story stout stove straight strain strand strange stranger strap strategy straw strawberry ",
    "stray streak stream street strength stress stretch strict stride strike string strip stripe ",
    "strive stroke stroll strong structure struggle stubborn stuck student studio study stuff ",
    "stumble stump stun stunt stupid sturdy style subject submit subscribe subsequent subset ",
    "substance substantial substitute subtask subtle subtract suburb succeed success such suck ",
    "sudden suffer sufficient sugar suggest suit suitable suite sulfur sum summarize summary ",
    "summer summit summon sun sunday sunny sunrise sunset super superb superior supermarket ",
    "supervise supper supply support suppose suppress supreme sure surface surge surgeon surgery ",
    "surname surplus surprise surrender surround survey survive suspect suspend sustain svg ",
    "swallow swamp swan swap swarm sway swear sweat sweep sweet swell swept swift swim swing ",
    "switch sword swore sworn symbol symmetry sympathy symptom sync synchronize syndrome syntax ",
    "synthesis system tab table tablet tackle tact tag tags tail tailor take tale talent talk ",
    "tall tame tan tangle tank tap tape target tariff task tasks taste tauri tax taxi tea teach ",
    "teacher team tear tease tech technical technique technology tedious teen teeth telegraph ",
    "telephone telescope television tell temper template temple temporary tempt ten tenant tend ",
    "tendency tender tennis tense tension tent tenth term terminal terminate terrace terrible ",
    "terrific territory terror test testify testimony text texture than thank that that's the ",
    "theater their them theme themselves then theory therapy there there's therefore thermal ",
    "these they they'd they'll they're they've thick thief thigh thin thing think third thirst ",
    "thirteen thirty this thorn thorough those though thought thousand thread threat threaten ",
    "three threshold threw thrift thrill thrive throat throne through throughout throw thrust ",
    "thumb thunder thursday thus tick ticket tide tidy tie tier tiger tight tile till tilt timber ",
    "time timeline timeout timer timestamp tin tiny tip tire tissue title to toast tobacco today ",
    "toddler todo toe together toil toilet token told tolerate toll tomato tomb tomorrow ton tone ",
    "tongue tonight too took tool tooth top topic torch tore torn tornado torpedo torrent ",
    "tortoise toss total touch tough tour tourist tournament tow toward towel tower town toxic ",
    "toy trace track tract trade tradition traffic tragedy trail train trait traitor tram trample ",
    "tranquil transact transclusion transfer transform transit translate transmit transparent ",
    "transport trap trash trauma travel tray tread treasure treat treaty tree trek tremble ",
    "tremendous trench trend trial triangle tribe tribute trick tricky trigger trim trio trip ",
    "triple triumph trivial troop trophy tropic trouble trough trousers trout truck true truly ",
    "trumpet trunk trust truth try tub tube tuck tuesday tuft tug tulip tumble tuna tune tunnel ",
    "turbine turf turkey turmoil turn turtle tutor twelve twenty twice twig twilight twin twist ",
    "two type typical tyrant ugly ultimate umbrella unable unanimous unaware uncle unclear ",
    "uncover under undergo underlie underline undermine understand undertake undo uneasy uneven ",
    "unexpected unfair unfold unfortunate unhappy uniform unify union unique unit unite unity ",
    "universal universe university unjust unknown unless unlike unlikely unload unlock ",
    "unnecessary unpack unpleasant unreal unrelated unsafe unseen unstable untidy until unusual ",
    "unveil up update upgrade uphold upload upon upper upright uproar upset upside upstairs ",
    "upstream upward urban urge urgent url us usage use useful user using usual utility utilize ",
    "utmost utter vacant vacation vacuum vague vain valid valley valuable value valve van vanish ",
    "vanity vapor variable variant variation variety various vary vase vast vault vector ",
    "vegetable vehicle veil vein velocity velvet vendor venture venue verb verbal verdict verge ",
    "verify versatile verse version versus vertical very vessel vest veteran veto via viable ",
    "vibrant vicious victim victory video view viewer vigor villa village villain vine vinegar ",
    "violate violence violent violet violin virtual virtue virus visa visible vision visit ",
    "visitor visual vital vitamin vivid vocabulary vocal voice void volatile volcano volley volt ",
    "volume voluntary volunteer vote voucher vow vowel voyage vulgar vulnerable wade wafer wage ",
    "wagon waist wait waiter waiting waive wake walk wall wallet walnut wander want war ward ",
    "warehouse warm warmth warn warning warp warrant warrior was wash wasm wasp waste watch water ",
    "waterfall watt wave wax way we weak wealth wealthy weapon wear weary weather weave web ",
    "webassembly webhook wedding wedge wednesday weed week weekend weekly weep weigh weight weird ",
    "welcome weld welfare well went were weren't west wet whale what what's whatever wheat wheel ",
    "when whenever where where's whereas whereby wherever whether which while whim whip whirl ",
    "whisper whistle white who who's whoever whole wholesale whom whose why wick wicked wide ",
    "widow width wife wikilink wild wildlife will willing willow win wind window windows wine ",
    "wing wink winner winter wipe wire wisdom wise wish wit witch with withdraw wither within ",
    "without witness wizard woke wolf woman women won won't wonder wonderful wood wooden wool ",
    "word words work worker workflow workout workspace world worm worn worry worse worship worst ",
    "worth worthy would wouldn't wound wove wrap wrapper wrath wreath wreck wrench wrest wrestle ",
    "wrist write writer writing written wrong wrote yard yarn yawn yeah year yearly yearn yeast ",
    "yell yellow yes yesterday yet yield yoga yogurt yoke you you'd you'll you're you've young ",
    "your yours yourself youth zeal zebra zero zest zip zone zoo zoom ",
);

const BUILTIN_PL_WORDS: &str = concat!(
    "a aby adres aktualizacja aktualnie aktualny aktywny albo ale algorytm alias android ",
    "angielski ani aniżeli api aplikacja architektura archiwizacja archiwum argument arkusz ",
    "artykuł aspekt asystent atak atmosfera audyt autor awaria backlink badanie bajt bank ",
    "bardziej bardzo baza bez bezpieczeństwo bezpiecznie bezpośrednio bezpłatny biały biblioteka ",
    "biec bieg bieżący bilet biurko biuro bliski blisko blok blokada blokowy bo bogaty bok brak ",
    "brat brać brulion brzeg brzmi brązowy budowa budować budżet bufor byli być była było byłoby ",
    "były byłyby ból błąd błądź błędnie błędny błędów cała całe całkowity całość cały cecha cel ",
    "cena cennik centralny centrum chcieć chcę chociaż chodzić choroba choć chronić chwila chwili ",
    "chwilowo chęć cicho cichy ciemny cienki ciepły ciąg ciągle ciężki cli co codziennie ",
    "codzienny coraz coś css csv czas czasami czasem czasu czego czekać czemu czerwony ",
    "czterdzieści cztery czwartek czwarty czy czyj czyn czynnik czynność czysty czytanie czytać ",
    "czyścić cząstka często częsty częściowo część człowiek dach daj dalej daleki daleko dana ",
    "dane danych data dawno dawny decydujący decyzja dedykowany definicja deklaracja dekodować ",
    "delegować delikatny demo demonstracja desktop detal dialog dioda dla dlaczego dni dnia dniem ",
    "do dobra dobry dobrze dodaj dodanie dodatek dodatkowy dodać dokument dokumentacja dokąd ",
    "dokładnie dokładny dolny dom domena domyślnie domyślny dopasować dopiero dopisać dopisek ",
    "dopóki doradca dostarczyć dostawca dostać dostęp dostępny dosyć dotknąć dotyczyć dotąd ",
    "dowolny doświadczenie dość droga drogi drogo drugi druk drukować drzewo duża duże dużo duży ",
    "dwa dwadzieścia dwie dwieście dwoje dynamiczny dyrekcja dysk dyskusja działa działają ",
    "działający działanie działać dziecko dzielić dziennik dzienny dziesiąty dziesięć dzień ",
    "dzisiaj dziwny dzięki dziś dzwon dzwonek dłoń długi długo długość dźwięk edycja edytor ",
    "edytować efekt efektywny ekran eksperyment eksport eksportować elastyczny elektroniczny ",
    "element emalia emocja energia epoka era etap etykieta europa ewentualnie excalidraw fabryka ",
    "fakt faktycznie fala farba faza fałsz fałszywy fenomen figura filtr filtrować finanse finał ",
    "firma fiszka fiszki fizyczny fokus folder font forma format formatować formularz forum ",
    "fotografia fragment front frontmatter fsrs funkcja funkcjonalność funkcjonować fuzja galeria ",
    "gama garaż garść gazeta gałąź gałęzi gdzie gdziekolwiek gdzieś generować genialny gest ",
    "godzina godzinny gorszy gorący gospodarka gotowe gotowy gość gra graf grafika gramatyka ",
    "granica gratulacje grosz gruby grudzień grupa grupować gry grzeczny guzik gwarancja gwiazda ",
    "gwiazdka góra górny gęślą głos głowa głośny głównie główny głęboki głęboko habitacja halo ",
    "handel harmonia harmonogram hasła hasło hej herbata higiena hiperłącze historia historyczny ",
    "hobby hotel html humor hybryda i ich idea idealny identyfikator idiomy igła ikona ile iloraz ",
    "ilość im imię import importować inaczej incydent indeks indeksować indexeddb indywidualny ",
    "informacja informacje informatyka infrastruktura inicjatywa inicjał inna inne innowacja inny ",
    "innych inspiracja instalacja instalować instancja instrukcja instrument integracja ",
    "inteligencja intencja interakcja interes interfejs internet interwał intuicja inwestycja ios ",
    "istnieć istota istotny iż ja jabłko jadłospis jak jaka jaki jakie jakikolwiek jakiś ",
    "jakkolwiek jako jakość jam jasno jasny jazda jaźń je jechać jeden jedna jednak jedno ",
    "jednocześnie jednolity jednostka jedynie jedyny jedzenie jego jej jest jestem jesteś ",
    "jesteście jesteśmy jeszcze jeśli jeżeli json jutro już język kabel kalendarz karta kategoria ",
    "kawa kawałek każda każde każdy kiedy kiedykolwiek kiedyś kierować kierunek kieszeń kilka ",
    "kilkadziesiąt kilkanaście kilkaset kino klasa klasyczny klawiatura klawisz klej klient klik ",
    "kliknij kliknąć klimat klucz kluczowy kod kolejny kolor komentarz koniec kopia kopiuj ",
    "korzystać kosz krok krótki książka kto ktokolwiek ktoś która które którego której który których którym kubek kuchnia kula kultura kupić ",
    "kupować kurs kurtka kwadrat kwartał kwestia kwiat kwiecień kwota laboratorium lampa laptop ",
    "las lato lekarz lekcja lekki lekko lepiej lepszy lewy leżeć licencja liczba liczyć lider ",
    "lina linia link linuks linux lipiec list lista liść log logseq lokal lokalizacja lokalnie ",
    "lokalny lokata los lot lub lubić ludzie ludzki luka luksus luty ląd ma macierz magazyn maj ",
    "makro maksymalnie maksymalny mam mama mamy mapa marka markdown marzec maszyna matematyka ",
    "materiał mała małe mało mały media medycyna melanż melodia menu meta metadane metal metoda ",
    "metr mi miasto miejsce miejski miesiąc miesięczny mieć migawka migawki mikro milion mimo ",
    "minimalny minimum minister minuta minutnik mistrz miód między miękki mięso miłość miły mleko ",
    "mnóstwo moc mocny moda model moderacja moduł modyfikacja modyfikować mogli mogą mogąc mogę ",
    "mogła mogło moja moje mokry moment moneta monitor morze most mostek motyw motywacja mowa ",
    "może możliwości możliwość możliwy można mrówka mróz mu mur muzeum muzyka my mylić mysz ",
    "myszka myć myśl myśleć myśli myślnik mój mówić mężczyzna młodszy młody na nabrać nacisk ",
    "nacisnąć nad nadal nadawca nadać nadrzędny nagle nagranie nagrać nagroda nagły nagłówek naj ",
    "najlepiej najmniej najnowsze najpierw najważniejsze najważniejszy najwięcej naklejka ",
    "nakładka należeć należy naliczać namiot namówić nanosić napis napisać napisz naprawa ",
    "naprawdę naprawić naprzeciwko napój narada naraz narracja narzędzie naród nastrój następnie ",
    "następny następujący nasz nasza nasze naszych naturalny natychmiast nauczyciel nauka nawet ",
    "nawias nawigacja nawyk nawyki nazwa nazwać nazywać negatywny nie niebieski niebo niech nieco ",
    "niedawno niedobry niedziela niedługo niego niej niekiedy niektóry niemal niemiecki nienawiść ",
    "niepewny niepotrzebny niespodzianka niestety niewidoczny niewiele niezależny niezwykle nigdy ",
    "nigdzie nikt nim nimi niski niskie nisko noc nocny noga norma normalny nos nosić notacja ",
    "notatka notatki notatnik notować nowa nowe nowoczesny nowość nowy numer nuta o oba obie ",
    "obiekt obowiązek obraz obrazek obrót obserwacja obserwacje obserwować obsidian obszar ",
    "obsługa obsługiwać obu obywatel ocean ocena ocenić ochrona oczekiwać oczy od odbierać ",
    "odbiorca odbiór odbywać oddać oddział oddzielić odebrać odgadnąć odkryć odległość odmiana ",
    "odmówić odnaleźć odniesienie odnieść odnowić odporny odpowiadać odpowiedni odpowiednio ",
    "odpowiedź odrzucić odróżnić odtworzyć odtąd odwiedzić odwrócić odzyskać odświeżyć oferta ",
    "offline oficjalny ogień oglądać ograniczenie ograniczyć ogromny ogród ogólnie ogólny ",
    "ogłaszać okazja okienko okno okolica około okres określenie określić okrągły okulary okładka ",
    "olej omówić on ona one oni ono opcja opcje operacja operator opfs opieka opinia opis opisać ",
    "opracować oprócz optymalizacja optymalny opublikować opóźnienie opłata oraz orbita organ ",
    "organizacja organizować oryginalny oryginał orzech osada osiągnąć osoba osobisty osobno ",
    "osobowość ostatni ostatnio ostrzeżenie oszczędzać oszustwo otaczać oto otoczenie otrzymać ",
    "otwarty otwierać otworzyć otwórz outliner owija owijać owoc ozdoba oznaczać oznaczenie ",
    "oznaka ołówek ośrodek oświetlenie pacjent paczka padać pakiet palec paliwo pamięci pamiętać pamięć ",
    "pan panel pani panika papier para paradoks paragraf parametr parasol park parka parking ",
    "parlament partia partner pas pasek pasja pasować pasta paszport patrzeć pauza październik ",
    "pdf pensja perspektywa perła pewnie pewność pewny pełna pełne pełnić pełnotekstowy pełny ",
    "pieniądz pieniądze pieprz pierwsza pierwsze pierwszy pierścień pies pigułka piksel pin ",
    "pionowy piosenka pisanie pisarz pisać pismo pisz pita piwo piątek piąty pić piękno piękny ",
    "piętnaście piętro pięć pięćdziesiąt piłka plac plakat plan planeta planowanie planować ",
    "plastik platforma plaża plecak plik pliki plon plus po pobrać pobyt poczta poczucie początek ",
    "początkowy pod podanie podać podgląd podjąć podkładka podmiot podnieść podobnie podobny ",
    "podpis podpisać podróż podręcznik podstawa podstawowy podsumowanie podsumować podsumuj ",
    "podział podzielić podziwiać podłoga podłączyć poeta poezja pogląd pogoda pojawić pojazd ",
    "pojedynczy pojemność pojęcie pokazać pokaż pokolenie pokrywka pokryć pokusa pokój pola pole ",
    "polecać polecenie polecić polegać polityka polska polski pomaganie pomagać pomarańcza pomiar ",
    "pomimo pominięcie pominąć pomnik pomoc pomocnik pomocny pomysł pomysły pomyśleć pomóc ponad ",
    "poniedziałek ponieważ ponownie ponowny poparcie popołudnie popraw poprawa poprawić poprawka ",
    "poprawny poprzedni popularny popyt pora poradnik poranek poranny porcja poruszać porzucić ",
    "porządek porządkować porządkuj porównanie porównać posiadać posiłek pospolity post postać ",
    "postęp postępować poszukać posłuchać potem potencjał potok potrawa potrzeba potrzebny ",
    "potrzebować potwierdzenie potwierdzić potęga poufny poważny powiadomienie powiadomić powiat ",
    "powiedzieć powierzchnia powietrze powinien powinna powinni powinno powitać powiązania ",
    "powiązanie powiązać powiązań powoli powolny powracać powrót powstać powtarzać powtórzyć ",
    "powyższy powód powłoka poza pozbyć pozdrowienia poziom poznanie poznać pozostać pozostały ",
    "pozwalać pozwolenie pozwolić pozycja pozytywny połowa położenie położony południe połączenie ",
    "połączyć poświęcić pożar pożegnać pożyczka praca pracować pracownik pragnąć praktyczny ",
    "praktyka pralnia prawda prawdziwy prawie prawnik prawo prawy precyzja prezent prezentacja ",
    "prezes priorytet priorytety problem procedura procent proces procesor producent produkcja ",
    "produkt profesjonalny profil prognoza program programista projekcja projekt projektować ",
    "projekty promień promocja proponować propozycja prosić prosto prosty protokół prowadzić ",
    "prośba prysznic prywatność prywatny przeanalizować przebieg przechować przechwycić przecinek ",
    "przeciwko przeciwny przeciągnąć przed przede przedmiot przedsiębiorstwo przedstawić przedtem ",
    "przegląd przeglądarce przeglądarka przeglądać przejrzeć przejście przejść przekaz przekazać ",
    "przekonać przekroczyć przemysł przenieść przenosić przepis przepisać przeprowadzić przepływ ",
    "przerwa przerwać przestawić przestać przestrzeń przesunąć przeszkoda przesłanie przesłać ",
    "przetestować przetwarzać przetłumaczyć przewaga przewijać przewodnik przewrócić przez ",
    "przeznaczenie przeładowanie przeładowaniu przeładować przełączyć przeżyć przy przybliżyć ",
    "przybyć przychodzić przycisk przyciągać przyczyna przydatny przydać przygoda przygotować ",
    "przyjaciel przyjazd przyjemny przyjąć przyjęcie przykład przykładowy przykładową przynieść ",
    "przypadek przypisać przypiąć przypomnienia przypomnienie przypomnieć przyroda przystanek ",
    "przyszłość przyszły przysłać przywracanie przywracać przywrócić przywróć przyznać przyłączyć ",
    "przód próba próbka próbować prócz próg prąd prędkość pszczoła ptak publiczny publikacja ",
    "publikować pudełko pulpit punkt punktualny pusty puszczać puszka pytanie pytać pył pół półka ",
    "północ później późno późny płaca płacić płaszcz płatek płeć płyn płynny płynąć płyta qr ",
    "rabaty rachunek rada radio radosny radość ramię rana ranga rano raport rata ratować raz ",
    "razem rdzenia rdzeniu rdzeń reakcja realizacja realizować realny recenzja recepta redakcja ",
    "redaktor redukcja referencja reforma regał region regularny reguła rejestr rejestracja ",
    "reklama rekomendacja rekord rekreacja relacja relaks religia remont renoma replika ",
    "reprezentować restauracja reszta retencja rewelacja rewizja rewolucja rezerwa rezerwacja ",
    "rezygnować robak robić roboczy roboczą robot robota roboty rocznica roczny rodzaj rodzic ",
    "rodzice rodzina rok rola rosnąć rower rozdział rozkład rozmiar rozmowa rozpocząć rozpoznać ",
    "rozrywka rozszerzenia rozszerzenie rozszerzyć rozum rozumieć rozważyć rozwijać rozwiązanie ",
    "rozwiązać rozwój roślina rpc ruch ruchomy rudy rura rust ruszać ruszyć ryba rynek rysować ",
    "rysunek rytm rywal ryzyko rzecz rzeczywiście rzeka rzemiosło rzucać rzucić rzut rzymski rząd ",
    "ręcznie ręczny ręka rękaw sala sam sama samo samochód samodzielny samolot samotny sankcja ",
    "satelita satysfakcja sałatka scena schemat schody schować schronienie sekcja sekret ",
    "sekretarz sektor sekund sekunda selekcja semestr sen senior sens sensowny serce seria serial ",
    "sernik serwer sesja setka sezon sfera siatka siedem siedemdziesiąt siedemnasty siedemnaście ",
    "siedzieć sierpień sieć silnik silny siostra się sięgać siła siłownia skakać skala skan ",
    "skaner skanować skarb skarga skazać sklep skoczyć skok skonfigurować skopiować skoroszyt ",
    "skorzystać skończyć skrajny skrypt skrzydło skrzynia skrzynka skrócić skrót skróty skuteczny ",
    "skutek skóra skąd skład składać składnik skłonić smak smarować smok smutek smutny sny sobota ",
    "socjalny soczewka sofa sok solidny solo sonda sos spacer spacja spadać spadek spakować ",
    "spalić spać specjalista specjalnie specjalny specyfikacja spektakl spełnić spis spisać ",
    "spodnie spodziewać spokojnie spokojny spokój sport sposób spotkanie spotkać społeczność ",
    "społeczny sprawa sprawdzać sprawdzić sprawdź sprawiedliwy sprawny sprostowanie sprowadzić ",
    "sprytny sprzeciw sprzeczny sprzedać sprzedaż sprzątać sprzęt spróbować spód spójny spóźnić ",
    "spędzić spłacić spłata srebrny srebro ssak stacja stadion stado stale stan standard ",
    "stanowisko stanąć starać start startować stary statek statyczny statystyka statystyki staw ",
    "stawiać stawka stać stały stempel sterować sterta sto stolica stop stopa stopień stopniowo ",
    "stos stosować stosunek stowarzyszenie stołek strach stracić strata strategia strefa stres ",
    "strona strony strzał strzec strzelać strój student studia studio studiować studnia stulecie ",
    "styczeń styl stymulować stół stąd subskrypcja substancja subtelny suchy sufit sugerować ",
    "sugestia sukces suknia suma sumienie surowy suszyć suwak svg sweter swoboda swobodny swoja ",
    "swoje swój sygnatura sygnał symbol symetria sympatia symulacja syn synchronizacja ",
    "synchronizować syndrom synteza system sytuacja szablon szablony szacować szacunek szafa ",
    "szalik szansa szary szczebel szczegół szczegółowy szczegóły szczery szczotka szczyt ",
    "szczęście szczęśliwy szef szereg szeroki szeroko szesnaście sześć sześćdziesiąt szkic szkoda ",
    "szkolenie szkoła szkło szlachetny szlak sznur szok szosa szpak szpital sztuczny sztuka ",
    "szuflada szukaj szukać szum szyba szybka szybki szybko szyfrowanie szyfrować szyja szynka ",
    "sól sąd sądzić sąsiad sędzia słabo słaby słodki słowa słownik słowo słońce słuchawka słuchać ",
    "sługa słuszny służyć słychać słynny słyszeć ta tabela tablet tablica taca tag tagi tajemnica ",
    "tajny tak taka taki takie taksówka także talent talerz tam tamten tani taniec tanio tarcza ",
    "targ taryfa tata tauri tańczyć taśma te teatr techniczny technika technologia tego tej tekst ",
    "tekstowy tektura telefon telegram temat temperatura tempo ten tendencja tenis tenor ",
    "teoretyczny teoria terapia teraz termin terminal terminy test tester testować to ton towar ",
    "towarzystwo tożsamość tradycja tradycyjny trafić trafny tragedia traktować tramwaj ",
    "transakcja transfer transformacja transport trasa trawa trefl trening trenować treść trud ",
    "trudność trudny trwać trwały tryb trzeba trzeci trzy trzydzieści trzymać trzynaście trąba tu ",
    "tuba tutaj tutor twardy twarz twoja twoje tworzyć twój twórca twórczość ty tydzień ",
    "tygodniowy tylko tym tymczasem tymczasowy typ typowy tysiąc tytuł tytułem tęcza tędy tęsknić ",
    "tętno tłok tłum tłumacz tłumaczyć tłusty tłuszcz u ubiegły ubierać ubogi ubytek ucho uchwała ",
    "uchwyt uciec ucieczka uczciwy uczeń uczucie uczyć udany udać udało udogodnienie udostępnić ",
    "udowodnić udział udzielić ufać ugoda ujrzeć ujęcie ukazać ukończyć ukryty ukryć układ ",
    "układać ulga ulica ulotka ulubione ulubiony umiejętność umieć umieścić umowa umysł unia ",
    "unikalny unikat unikać uniwersalny uniwersytet unosić upadek upał upodobanie upomnieć ",
    "uprawnienia uprawnienie uprościć uprzedzić upust upłynąć url urlop urodziny uruchamiać ",
    "uruchomić urząd urządzenia urządzenie usiąść uspokoić usta ustalić ustawienia ustawienie ",
    "ustawić usterka usunąć usuwać usuń usługa usłyszeć utracić utrata utrwalić utrzymać utworzyć ",
    "utwór utwórz uwaga uważać uwielbiać uwierzyć uwolnić uwzględnić uzasadnić uzgodnić uznać ",
    "uzupełnić uzyskać ułamek uśmiech uświadomić użycie użyj użyteczny użytkownik używać użyć w ",
    "wad wada waga wagon wakacje walczyć walizka walka waluta wanna wariant warkocz warstwa ",
    "warsztat wart warto wartość warunek warzywo was wasm wasz wasza wasze ważne ważność ważny ",
    "wbrew wbudowany wcale wchłaniać wcielić wcześniej wcześniejszy wczoraj wczorajsze wczorajszy ",
    "wczytać wdech wdowa wdzięczny we web webassembly według wejście wejść wektor welon wena wers ",
    "werset wersja wertykalny wesele wesoły weterynarz wewnątrz wewnętrzny wezwać wg wgląd ",
    "wiaderko wiadomo wiadomość wiara wiata wiatr wibracja widelec wideo widoczny widok widownia ",
    "widzieć wiec wieczny wieczór wiedza wiedzieć wiek wiele wielki wielkość wielokrotnie ",
    "wielokrotny wieniec wieprz wierny wiersz wierzba wierzchołek wierzyć wieszak wieś wieść ",
    "wieża wikilink wilgoć wilk willa wina wino wiosna wiosło wirtualny wirus wisieć witaj ",
    "witamina witać witryna wiza wizja wizyta wiązać więcej większy więzienie więzy więź wiśnia ",
    "wkrótce wkład wkładać wkładka wniosek wnosić wnętrze woda wodny wojna wojsko wokół wola ",
    "woleć wolno wolność wolny wołać wpadać wpaść wpis wpisać wpisy wprost wprowadzać ",
    "wprowadzenie wprowadzić wpust wpół wpłacić wpłata wpływ wpływać wracać wraz wrażenie ",
    "wrzesień wrzucać wrzucić wrzątek wrócić wróg wróć wróżba wsad wsiąść wskazać wskazówka ",
    "wskaźnik wskutek wsparcie wspierać wspinać wspomnienie wspomnieć wspólnie wspólnota wspólny ",
    "wspólnym współpraca wstaw wstawać wstawić wstecz wstrzymać wstyd wstążka wstęp wstępny ",
    "wszechświat wszelako wszelki wszystkie wszystko wszędzie wtedy wtorek wtrącić wtyczka wujek ",
    "wulkan wy wybierać wybierz wybrać wybuch wybór wychodzić wychować wycieczka wyciszyć wyciąg ",
    "wyciągnąć wycofać wyczyścić wyczyść wydajność wydajny wydanie wydarzenia wydarzenie wydatek ",
    "wydawać wydawca wydać wydruk wydrukować wydział wyeksportować wygląd wyglądać wygoda wygodny ",
    "wygrać wyjazd wyjątek wyjątkowy wyjście wyjść wykaz wykonanie wykonać wykorzystać wykres ",
    "wykryć wykształcenie wylot wymaganie wymagać wymiana wymiar wymienić wymyślić wymóg ",
    "wynagrodzenie wynająć wynalazek wynik wynikać wynosić wyobrazić wyobraźnia wypadek wypisać ",
    "wypoczynek wyposażyć wypowiedź wypracować wyprawa wyprzedaż wypytać wypłata wyraz wyrazić ",
    "wyraźnie wyraźny wyruszyć wyrwać wyrzucić wyrównać wyróżnić wysiłek wysoki wysoko wysokość ",
    "wyspa wystarczyć wystawa wystawić wystać wystrój wystąpić występ wysunąć wysuszyć wysyłanie ",
    "wysyłać wyszukaj wyszukać wyszukiwanie wyszukiwarka wysłać wytworzyć wytwórnia wytłumaczyć ",
    "wywiad wywierać wywóz wyznaczyć wyzwanie wyłącz wyłącznie wyłączny wyłączyć wyścig ",
    "wyśmienity wyśrodkować wyświetlacz wyświetlić wyżej wyższy wyżywienie wzajemny wzdłuż ",
    "wzgórze wziąć wzmacniać wzmianka wzmocnić wzorzec wzrastać wzrok wzrost wzór wóz wózek wąski ",
    "wątek wątpliwość wąż wędrować węgiel węzeł władza własność własny właściciel właściwie ",
    "właściwy właśnie włos włókno włącz włączyć z za zaangażować zabawa zabierać zabić ",
    "zablokowany zablokować zabrać zabronić zabytek zachowanie zachować zachwyt zachód zachęcać ",
    "zaczekaj zacznij zaczynać zacząć zadania zadanie zadawać zadań zadbać zadeklarować ",
    "zadowolony zadzwonić zagadka zagadnienie zaginąć zaglądać zagnieżdżony zagnieżdżonymi ",
    "zagraniczny zagrożenie zahamować zaimplementować zainteresować zajmować zająć zajęcia ",
    "zajęcie zakaz zakazać zakażenie zakopane zakończyć zakres zakup zakupy zakład zakładać ",
    "zakładka zakładki zalecenie zaległe zaległy zaleta zależeć zaliczyć zamach zamawiać zamek ",
    "zamiana zamiast zamienić zamierzać zamieszkać zamień zamieścić zamknij zamknięty zamknąć ",
    "zamykać zamówienie zamówić zanotować zanurzyć zaokrąglić zaopatrzenie zapach zapakować ",
    "zapalić zapamiętać zapas zapasowy zapasową zapał zapałka zapewne zapewnić zapis zapisać ",
    "zapisy zapisywać zapisz zaplanowane zaplanować zapomnieć zapowiedź zapoznać zapraszać ",
    "zaprosić zaproszenie zapytanie zapytać zapytań zapłacić zapłata zapłon zarabiać zaradzić ",
    "zaraz zarzut zarząd zarządzać zasada zasięg zasobnik zasoby zaspokoić zastanowić zastać ",
    "zastosować zastosuj zastrzeżenie zastąpić zastępca zaszyfrować zasób zasłonić zasługiwać ",
    "zatem zatoka zatrzymaj zatrzymać zaufanie zauważyć zawartość zawiadomić zawierać zawiesić ",
    "zawieźć zawinić zawodnik zawodowy zawrzeć zawsze zawód zawór założenie założyć załączać ",
    "załącznik załączniki zaś zaśpiewać zażółć zbiory zbiór zbliżyć zboże zbrodnia zbudować zbyt ",
    "zbyteczny zdalny zdanie zdarzenia zdarzenie zdać zdecydować zdejmować zderzenie zdjęcia ",
    "zdjęcie zdobyć zdolność zdolny zdrowie zdrowy zdziwić zdążyć ze zebrać zegar zegarek zejść ",
    "zero zerwać zespół zestaw zestawienie zeszyt zewnątrz zewnętrzny zezwolić zgadnąć zgadzać ",
    "zgoda zgodnie zgodny zgon zgubić zgłosić ziarno zielony ziemia ziemniak zima zimny zip zjazd ",
    "zjeść zmiana zmiany zmienić zmierzyć zmień zmniejszyć zmusić zmysł zmęczenie zmęczony ",
    "znaczenie znacznie znaczny znaczyć znajdź znajomość znajomy znak znakomity znaleźć znany ",
    "zniknąć zniszczyć znowu znów zobacz zobaczyć zobowiązać zoo zorientować zostawić zostać ",
    "zrabować zranić zrealizować zresztą zrezygnować zrobione zrobić zrozumiały zrozumieć zryw ",
    "zrób zróżnicowany zupa zupełnie zupełny zutylizować zużycie zważyć zwiać zwiedzać zwierzak ",
    "zwierzę zwijanie zwijać związać związek zwiększyć zwrot zwrócić zwycięstwo zwycięzca zwykle ",
    "zwykły zła złe zło złoto złoty złość złożony złożyć zły ósemka ósmy ćwiczenia ćwiczenie ",
    "ładny ładować ładunek łatwo łatwy łóżko łącz łącze łączny łączyć ściana ścieżka ścisły ściśle ",
    "ślad śliczny ślina śliski śmiać śmiałość śmiały śmiech śmieci śmierć śmieszny śmieć ",
    "śniadanie śnieg śpiew śpiewać średni średnica średnio środa środek środkowy środowisko śruba ",
    "świadczyć świadomość świadomy świat światowy światło świeca świecić świeży świt święto ",
    "święty źle źrebak źródło żaden żadna żadne żagiel żal żart że żebrać żeby żeglować żelazo ",
    "żona życie życzenie życzyć żywność żywot żywy żyć żyła żółty żółw żądanie ",
);

const BUILTIN_DE_WORDS: &str = concat!(
    "ab abbrechen abend aber abhängig abhängigkeit abkürzung abschließen abschluss abschnitt acht ",
    "agent akku akte aktie aktiv aktivieren aktivität aktuelle akzeptieren alarm album ",
    "algorithmus alias alle allerdings alles allgemein als also alt alter alternativ alternative ",
    "am amt an analysieren anbieten anbieter ander andere anfang anforderung angst anhang ",
    "anhängen anker anleitung anmelden anmeldung anmerkung anpassen anpassung anruf anschließen ",
    "anschluss ansicht ansprechen antwort antworten anweisung anwenden anwender anwendung ",
    "anzeigen apfel api app april arbeit arbeiten arbeiter arbeitsbereich arbeitsplatz ",
    "architektur archiv archivieren argument arm armee art artikel arzt asche assistent atem ",
    "atmen atom auch auf aufbauen aufbewahren aufgabe aufgaben aufheben auflösen auflösung ",
    "aufmerksam aufnahme aufnehmen aufrufen aufräumen aufschreiben aufstehen aufstellen ",
    "aufzeichnen aufzeichnung auge augenblick aus ausbildung ausdruck ausdrücken ausführen ",
    "ausführung ausfüllen ausgeben ausgleich auskunft auslassen auslösen ausnahme ausprobieren ",
    "ausreichen ausrichten ausschalten ausschließen ausschnitt aussehen ausstellen aussuchen ",
    "austausch austauschen auswahl auswechseln auswerten auswertung auswirkung auswählen ",
    "auszeichnen auto automatisch autor außen außer außerdem außerhalb bach backlink backup bad ",
    "baden bahn bald ball band bank bar beispiel benachrichtigung bereich berg bericht berichten ",
    "beruf beschließen beschreiben beschreibung beschränken beschäftigen beschützen beseitigen ",
    "besitzen besitzer besonders besprechen besprechung besser best bestandteil bestehen ",
    "bestellen bestellung bestimmen bestimmt bestimmung bestätigen bestätigung besuchen besucher ",
    "beteiligen beteiligung beten betrachten betreffen betreiben betreuen bett beurteilen bevor ",
    "bevorzugen bewahren bewegung beweisen bewerben bewerbung bewerten bewertung bewusstsein ",
    "bezahlen bezeichnen bezeichnung beziehen beziehung bezug bibliothek biene bier bild ",
    "bildschirm bio birne bis bitte blass blatt blau blick blind blitz block blockieren blog ",
    "blond bloß blume blut blüte boden bogen bohne bonus bookmark boot bord bote botschaft box ",
    "brand brauchen braun brav breit brett brief broschüre brot browser brulion brust buch ",
    "buchstabe bucht bund bunt burg bus busch byte bär börse böse bühne büro cache cafe chaos ",
    "chat check checkliste chef chip chor circa clip code codeblock computer container cool couch ",
    "creme csv dabei dach dadurch dafür daher dahin damit dampf danach dank danke dann daran ",
    "darauf darin darum das dass datei dateien daten datenbank datum dauer dauerhaft davon davor ",
    "dazu decke definieren definition dein deine delegieren delta dem den denn depot der deren ",
    "des desto detail deutlich deutsch deutschland dezember diagramm dialog dich dicht dick die ",
    "dieb dienstag dies diese dieser dieses differenz ding dinge dir diskussion diskutieren doch ",
    "dokument dokumentation donnerstag dorf dort dose dosis draht drama drang drauf dreck drei ",
    "dringend dritt druck du duft dumm dumpf dunkel dunkelheit dunkelmodus durch durchaus ",
    "durchführen durchführung durchgang durchgehen durchlesen durchschnitt durchsetzen ",
    "durchsuchen durst dynamisch dünn eben ebene ebenfalls echo echt ecke edel editieren editor ",
    "effektiv egal ehe eher ehre ei eiche eigen eigenschaft eigentlich eigentum eile eilen eilig ",
    "ein einander einbauen einblick einbringen eindeutig eindruck eine einem einen einer eines ",
    "einfach einfluss einführen einführung eingabe eingeben eingehen einhalten einheitlich einig ",
    "einkaufen einkommen einladen einladung einlegen einleiten einleitung einnehmen einpacken ",
    "einplanen einreichen einrichten einrichtung eins einschalten einschließen einschließlich ",
    "einschränken einschätzen einsehen einsetzen einsicht einsparen einstellen einstellung ",
    "einstellungen einstieg einteilen eintrag eintragen eintreffen eintreten einverstanden ",
    "einzelheit eis eisen elektrisch elektronisch elend elf elite email empfangen empfehlen ",
    "empfehlung empfinden empfänger ende enden endgültig eng engel englisch enkel enorm entdecken ",
    "entdeckung ente entfernen entfernt entfernung entgegen enthalten entlassen entlasten ",
    "entnehmen entscheiden entscheidung entschieden entschließen entschuldigen entschuldigung ",
    "entspannen entsprechen entsprechend entstehen entweder entwerfen entwickeln entwickler ",
    "entwicklung entwurf er erbe erben erbse erde ereignis erfahren erfahrung erfassen erfinden ",
    "erfindung erfolgen erfolgreich erforderlich erfordern erforschen erfüllen ergebnis ergreifen ",
    "ergänzen ergänzung erhalten erheblich erholung erhöhung erinnern erinnerung erinnerungen ",
    "erkennen erkenntnis erklären erklärung erkundigen erlangen erlauben erlaubnis erleben ",
    "erlebnis erledigen erledigt erleichtern erlernen ermitteln ermöglichen ernst ernte ernähren ",
    "ernährung erreichen errichten erschaffen erscheinen erscheinung erschließen ersetzen erst ",
    "erstaunlich erste erstellen erstmals erteilen ertragen erwachen erwachsen erwachsene ",
    "erwarten erwartung erweisen erweitern erweiterung erweiterungen erwerben erwidern erwähnen ",
    "erwünscht erzeugen erziehen erziehung erzielen erzählen erzählung eröffnen eröffnung es esel ",
    "essen essig etage ethik etwa etwas euch euer eure euren eurer euro eventuell ewig exakt ",
    "existenz existieren exklusiv experiment export exportieren extra fach fahne fahrkarte fahrt ",
    "fahrzeug fall falle falls falte fan fang fantasie farbe fass fast faul faust fazit februar ",
    "feder fehler feier feige fein feind feld fell fels fenster fern ferne fernsehen ferse fertig ",
    "fest festigen festlegen festsetzen feststellen feststellung fett feuer figur film filter ",
    "finanzen finanziell finden firma fisch flach fleck fleiß flexibel flink flott flug flugzeug ",
    "flur fluss flut flöte fokus folge folie font forderung form format formatieren formular ",
    "forschen forschung forst fort fortfahren fortführen fortsetzen fortsetzung forum foto ",
    "fotograf fotografieren frage frau frech frei freigabe freigeben freiheit freitag freiwillig ",
    "freizeit fremd fremdsprache freundin freundlich freundschaft friedlich frist froh front ",
    "frontmatter frost fröhlich früh frühling frühstück fuchs fund fundament funke funktion ",
    "funktionell funktionieren fuß fähig fähigkeit fügen fülle fünf fünfzehn für gabe gabel gang ",
    "gans ganz ganze gar garantie garantieren gas gasse gast geben gebet gebot gebrauch ",
    "gebrauchen geburtstag gebühren gedanken geduldig gedächtnis geeignet gefallen gefährden ",
    "gefährlich gefäß gegen gegensatz gegenseitig gegenstand gegenteil gegenwart gegenüber ",
    "geheimnis gehen gehör geist gelb geld gelingen gelöscht gemeinde gemeinsam gemeinschaft ",
    "gemäß gemüt gemütlich genau genehmigen genehmigung generation generell genie genießen genug ",
    "geradeaus gerechtigkeit gern gerne gerät geräusch gesamt geschehen geschenk geschichte ",
    "geschickt geschlecht geschlossen geschmack geschwindigkeit geschwister geschäft geschäftlich ",
    "gesellschaft gesetzlich gespannt gespeichert gespräch gestalten gestaltung geste gestehen ",
    "gestern gesundheit gewaltig gewinnen gewinner gewissen gewohnheit gewohnheiten gewähren ",
    "gewährleisten gewöhnen gewöhnlich gibt gift gigabyte glanz glas glatt gleich gleis glied gliederung ",
    "glut glück gnade gold golf gott grab grad grafik grafisch gramm grammatik gras gratulieren ",
    "grau grell grenzenlos griff grill grob groß großartig großmutter großvater großzügig grube ",
    "grund grundlage grundsatz grundsätzlich gruppe gruß größe größtenteils grün gründlich ",
    "gründung grüne gummi gunst gurke gurt gut gymnasium güte haar haben habit hafen hafer haft ",
    "hagel hahn haken halb halle hallo halm hals halt hand handlung handschrift handwerk handy ",
    "hang harmonie hart hase hass hast hat hauch hauen haupt hauptsache hauptstadt hauptsächlich ",
    "haus haushalt haut hebel heben hecke heer hefe heft heil heim heiraten heiß held hell ",
    "helligkeit hellmodus helm hemd her herab heran herd herde herkommen herkunft herr herrlich ",
    "herrschaft herrschen herstellen hersteller herstellung herum herunter hervorragend herz ",
    "herzlich heu heute hexe hier hilfe hilfreich hin hinab hindernis hinführen hingegen hingehen ",
    "hinlegen hinnehmen hinsehen hinsetzen hinsicht hinsichtlich hinstellen hintergrund hinterher ",
    "hinterlassen hinweis hinweisen hinzu hinzufügen hirn hitze hobby hoch hochzeit hof ",
    "hoffentlich hoffnung hohl holen holz honig horizont horn hose host hotel html hub huhn human ",
    "humor hund hupe hut härte höchstens höhe höhle hölle hören hörer hüfte hügel hülle hürde ",
    "hüten hütte ich ideal idee ideen identifizieren identisch identität ignorieren ihm ihn ihnen ",
    "ihr ihre ihrem ihren ihrer ihres illustrieren im image immer immerhin immun implementieren ",
    "implizieren import importieren in indem index individuell individuum industrie info ",
    "information informieren ingenieur inhalt inhaltlich initialisieren initiative inklusive ",
    "innen innerhalb innig innovation insel insgesamt insofern inspiration installieren institut ",
    "instrument integration integrieren intelligent intelligenz intensiv interaktion interaktiv ",
    "interessant interesse interessieren interface international internet interpretieren ",
    "intervall interview intim intuition inventar investieren investition inzwischen ios ",
    "irgendein irgendetwas irgendwann irgendwie irgendwo irre irren isolieren ist ja jacke jagd ",
    "jagen jahr jahreszeit jahrhundert jahrzehnt je jede jedem jeden jeder jedermann jederzeit ",
    "jedes jedoch jene jenem jenen jener jenes jetzt job journal journalist jubel jugendlich juli ",
    "jung junge juni jura jury juwel jäger jährlich kabel kahl kakao kalb kalender kalk ",
    "kalkulieren kalt kamel kamin kamm kampf kanal kann kanne kante kapazität kappe karriere ",
    "karte kartoffel kasse katastrophe kategorie katze kauen kauf kaum keck kegel kehle keim kein ",
    "keine keinesfalls keineswegs keks kennenlernen kenntnis kennzeichen kerl kern kerze kette ",
    "kick kies kilo kilogramm kilometer kind kindheit kinn kino kiosk kippe kiste kita klage ",
    "klang klar klarer klarheit klassisch kleid kleidung klein kleinigkeit klick kliff klima ",
    "klotz klub klug knabe knall knapp knick knie knien kniff knopf koch kohl kohle kombi ",
    "kombination kombinieren komik komma kommentar kommentieren kommerziell kommunikation ",
    "kommunizieren kompetent kompetenz komplett komplikation kompliment kompliziert komponente ",
    "komponieren kompromiss konferenz konfiguration konfigurieren konflikt konkret konkurrenz ",
    "konsequent konsequenz konstant konstruieren konstruktion kontakt kontext kontinent konto ",
    "kontrast kontrolle kontrollieren konvention konversation konvertieren konzentration ",
    "konzentrieren kooperation kooperieren koordinieren kopf kopfhörer kopie kopieren korb korn ",
    "korrektur korrespondieren kost kostenlos krach kraft kram kran krank krankenhaus krankheit ",
    "kranz kraut krebs kreis kreislauf kreuz kreuzung krieg krimi krise kriterium kritiker ",
    "kritisch krone krug krumm krähe kröte kugel kuh kult kund kunde kunst kur kurs kurve kurz ",
    "kuss käfer käfig kälte käse könig körperlich küche kühl kühlschrank kühn kündigen kündigung ",
    "künstler künstlerisch künstlich kürze kürzel kürzer kürzlich küste labor lache lachs lack ",
    "lade laden lader lage lager lahm laie lamm lampe land landkarte landschaft landwirtschaft ",
    "lang langjährig langweilig lassen last latte lau laub lauf laune laut lautsprecher lava ",
    "leben lebendig lebenslauf lebensmittel leber leder ledig leer leere leeren legal legen lehm ",
    "lehne lehre leib leid leidenschaft leim leine leise leistung lernkarten lese lesen leser ",
    "leserlich lesezeichen letzte letztendlich letztens letztlich leuchten leute licht lid lieb ",
    "liebe lied lieferant lieferung liga lila lilie limit linde linie link linke links linse ",
    "linux lippe list liste liter literatur lizenz lob loben loch locke log logik logo lohn lokal ",
    "los losgehen loslassen loslegen lotse luft luke lunge lupe lust luxus lyrik länge lärm ",
    "löschen lösen löwe lücke lüge lügen machen macht magen mager magie mahl mahlzeit mai mail ",
    "mais major makel makro mal malen maler mama man manchmal mango manko mann mannschaft mappe ",
    "mark markdown marke markieren markierung markt maschine maske masse mast material mathematik ",
    "matt matte mauer maul maus maß maßnahme mechanik mechanisch medikament meer mehl mehr ",
    "mehrfach mehrheit mehrmals mehrwert meile mein meine meist meistens meistern meisterschaft ",
    "memo menge mensa menschen menschheit menschlich menü merkwürdig messe metadaten meter metro ",
    "mich miene mies miete mikro milch mild milde milliarde mimik minderheit mindestens mine ",
    "minister minus minute mir mischung missbrauch misserfolg misslingen misstrauen missverstehen ",
    "missverständnis mist mit mitarbeit mitarbeiter mitbringen miteinander mitfahren mitführen ",
    "mitgeben mitgehen mitglied mitkommen mitleid mitmachen mitnehmen mitschreiben mitte ",
    "mitteilen mitteilung mittelalter mittelpunkt mitternacht mittlere mittlerweile mittwoch ",
    "mitunter mitwirken mixen mobil mobiltelefon mode moderieren modifizieren modul modus mohn ",
    "momentan monat monatlich mond montag montieren moor moos moral moralisch mord morgen motiv ",
    "motivieren motor motto mulde multiplizieren mund muse musik musikalisch muss mut mutig mutti ",
    "muße mähen männlich märz möbel mögen möglicherweise möglichkeit möhre mönch möwe mücke müde ",
    "müdigkeit mühe mühelos mühen mühle müll mündlich münze mütze nach nachbarschaft nachdenken ",
    "nachdenklich nachdruck nacheinander nachfolge nachfolger nachfrage nachfragen nachgeben ",
    "nachgehen nachhelfen nachholen nachkommen nachlassen nachlesen nachmachen nachmittag ",
    "nachname nachprüfen nachrechnen nachricht nachrichten nachschauen nachschlagen nachsehen ",
    "nachsicht nacht nachteil nachtrag nachträglich nachvollziehen nachweis nachweisen nackt ",
    "nadel nagel nagen nah nahe nahelegen nahen nahrhaft naht naiv name namentlich narbe narr ",
    "nase nass national natur natürlich nebel neben nebenbei nebeneinander nebensache ",
    "nebenwirkung nebst neffe neid neige nein nennenswert neon nerv nest nett netto netz netzwerk ",
    "neu neue neuer neuerdings neues neugierig neuigkeit neun neunzehn nicht nichts nie ",
    "niederlage niederlassen niederlegen niederschreiben niedrige niere niete nirgends nirgendwo ",
    "nobel noch nochmals nord norm normalerweise normalisieren not notar note notieren notiz ",
    "notizbuch notizen notwendig notwendigkeit november nudel null nummer nun nur nuss nutz ",
    "nächste nächstens nächtlich nähe nähen näher nässe nördlich nötig nüchtern nützlich oase ob ",
    "oben ober oberfläche oberflächlich oberhalb obgleich obhut obig objektiv obst oder ofen ",
    "offen offenbar offenbaren offensichtlich offensiv offiziell offline oft ohne ohnedies ohr ok ",
    "okay olive oma onkel opa oper operation operieren opfer opposition optik optimieren ",
    "optimismus optimistisch option orchester orden ordentlich order ordner organ organisation ",
    "organisatorisch organisch organisieren orgel orientieren orientierung original originell ",
    "orkan ort orten ortschaft ost osten oval ozean paar pacht pack page paket pakt palme panik ",
    "panne panorama papa papier pappe papst paradies paragraph parallel parameter park parkplatz ",
    "parlament partikel partnerschaft party pass passagier passieren passwort pasta paste pate ",
    "pauke pauschal pause pausieren pdf pech pedal pegel peinlich pelz perfektion periodisch ",
    "perle permanent personal perspektive persönlich persönlichkeit pest pfad pfahl pfand pfau ",
    "pfeil pferd pfiff pflanzen pflichtbewusst pflug pfote pfund phantasie phase philosophie ",
    "philosophisch photo physikalisch physisch phänomen piano pier pille pilot pilz pin pink ",
    "pirat piste pixel pizza plage plan plane planung platt plattform platz platzieren plausibel ",
    "play plump plus plötzlich poet pokal poker pol polar polen polieren politiker politisch ",
    "polizist polnisch polo pony pop popularität populär pore porto pose position post postkarte ",
    "potenziell praktikant praktikum praktisch praktizieren prall preis preisgeben preiswert ",
    "premiere prima prinz prinzipiell priorität privat privatsphäre privileg pro probe probieren ",
    "problem problematisch produktion produktiv produzent produzieren profession professionell ",
    "professor profi profilieren profitieren prognose programm programmieren programmierer ",
    "projekt projekte prominent proportion prosa prospekt prost protestieren protokoll protokolle ",
    "protokollieren prototyp provisorisch prozedur prunk präposition präsentation präsentieren ",
    "präsident präzision prüfen psalm psychisch psychologie psychologisch publikation publikum ",
    "publizieren pudel puder puls pult puma pumpe punkt puppe pur putz pädagogik pünktlich qr ",
    "quadratisch qual qualifikation qualifizieren qualität qualm quantität quark quartier quarz ",
    "quasi quelle quer queue quittung quiz quote rabe rache rad radar radfahren radfahrer radio ",
    "ragen rahm rampe rand rang ranke rasch rasen rasse rast rat raten ratgeber rational ",
    "rationell ratschlag ratte raub rauch rauh raum raupe raus reagieren reaktion real ",
    "realisieren realismus realistisch realität rebe rechnung recht rechtfertigen rechtlich ",
    "rechtmäßig rechts rechtschreibprüfung rechtschreibung rechtzeitig redakteur redaktion rede ",
    "reden reduzieren reell referent referenz referieren reflektieren reflexion reformieren regal ",
    "rege regel regelmäßig regelrecht regelung regen regie regieren regierung regional register ",
    "registrieren reh reibungslos reich reichhaltig reichlich reichtum reif reife reihe ",
    "reihenfolge reim rein reinigen reinigung reis reise reisende reiz reklamieren relativieren ",
    "relevant relevanz religion religiös renovieren rentabel rente reparatur reparieren reportage ",
    "reporter repräsentativ repräsentieren republik reservieren reserviert reservierung ",
    "respektabel respektieren respektive respektvoll ressource rest restaurant restlich resultat ",
    "resultieren reue reuen reuig revidieren revision revolution revue rezeption rhythmisch ",
    "rhythmus richtigkeit richtlinie richtung riese riff rille rind rinde ring rings rinne rippe ",
    "riskieren riss ritt ritze robe rock roh rohr rohstoff rolle rollstuhl roman romantik ",
    "romantisch rosa rose ross rost rot rotation rotieren rotte route routiniert royal rpc rubin ",
    "ruck rucksack rudel ruder ruf rufen ruhe ruhen ruhig ruhm ruin ruine rum rumpf rund runde ",
    "rundfunk rundgang rundreise rundschau rundschreiben russisch rust rute rutschen ruß räte ",
    "rätselhaft räume räumlich röhre röte röten rübe rückblick rückfahrt rückfrage rückgabe ",
    "rückgang rückgängig rückkehr rückmeldung rücknahme rückreise rückruf rückschlag rückschritt ",
    "rückseite rücksendung rücksetzen rücksicht rücksichtsvoll rücksprache rückstand rücktritt ",
    "rückweg rückwärts rückzahlung rückzug rüge rügen saal saat sache sachlich sachverhalt sack ",
    "safe saft saga sage sagen sahne saite sakko salat salbe saldo salon salve salz samen ",
    "sammlung samstag samt sand sanft sanieren sarg satellit satin satt satz sau sauberkeit sauer ",
    "sauerstoff saum sauna schablone schachtel schaf schaffen schal schalten schalter schaltung ",
    "scham schar schatten schau schaufenster schauspiel schauspieler scheiden scheidung scheinbar ",
    "scheinen scheitern schematisch schenken scherzen scheu schichten schicken schicksal schieben ",
    "schießen schildern schilderung schlafen schlagen schlagwort schlagzeile schlecht schleichen ",
    "schleife schleppen schleuse schlicht schließen schließfach schließlich schlimm schlitten ",
    "schlucken schlussfolgerung schlüssel schlüssig schmecken schmelzen schmerzen schmerzhaft ",
    "schmutzig schmücken schnappen schnappschuss schnecke schneide schneiden schneien schnell ",
    "schnelle schnelligkeit schnipsel schnittstelle schokolade schon schonend schoß schraube ",
    "schrauben schrecken schrecklich schreiben schreiber schreibtisch schreibung schreien ",
    "schreiten schrift schriftlich schriftsteller schriftstück schritt schrittweise schrumpfen ",
    "schränken schub schublade schuh schulden schuldig schulter schwanger schwangerschaft ",
    "schwanken schwankung schwarz schweben schweigen schwelle schwenken schwerlich schwerpunkt ",
    "schwester schwierig schwierigkeit schwimmen schwimmer schwinden schwingen schwingung ",
    "schwitzen schwäche schwächen schwören schädigen schädlich schätzen schätzung schön schönheit ",
    "schöpfen schöpfer schöpferisch schöpfung schüchtern schüssel schütteln schützen sechs ",
    "sechzehn see seele segel segen sehen sehenswert sehenswürdigkeit seher sehne sehnsucht sehr ",
    "seide seife seil sein seine seit seite seiten seitwärts sekretariat sekretär sekte sekunde ",
    "selb selbstbewusst selbstverständlich selbständig selig semantik semester semikolon senat ",
    "senden senf senke senkrecht sensation sensationell sense sensibel sensitiv september serie ",
    "serum server servieren sesam set setzen sich sicherheit sicherlich sicherung sicherungen ",
    "sicherungskopie sicht sichtbar sichtlich sie sieb siebzehn siedlung sieg siehe signalisieren ",
    "signatur signieren signifikant silbe silo simulation simulieren simultan sind sinn sinnlich ",
    "sinnvoll sinus sippe sirup sitte situation sitz sitzung skeptisch ski skizzieren slang slip ",
    "smart snack snob so socke soda sofa sofort sog sogar sogenannt sogleich sohle sohn soja ",
    "solar sold sole solidarisch solidarität soll solo somit sommerlich sonde sonderbar song ",
    "sonne sonntag sonst sorge sorgfalt sorgfältig sorte sortieren sortiment souverän sowie ",
    "sowieso soziologie sozusagen soße spalt spaltung span spanisch spann spannend spannung spatz ",
    "spazieren spaziergang spaß speck speer speicher speichern spektrum spekulation spekulieren ",
    "sperren spezialisieren spezialist speziell spezifisch spezifizieren spiegeln spiegelung ",
    "spiel spielraum spielzeug spieß spind spion spitz spitzname splitter splittern sporadisch ",
    "spore sporn sport sportler sportlich spott sprache sprachlich spray sprechen sprecher ",
    "sprechstunde sprengen springen sprinten sprit spritzen spuk spule spur spurt spärlich spät ",
    "später spätestens staat staatlich stab stabilisieren stabilität stadt staffeln stagnieren ",
    "stahl stall stamm stampfen stand standard standfest standhaft standort standpunkt star stark ",
    "starr start starten stationär statisch statistik statt stattfinden stattlich status stau ",
    "staub steckbrief stecknadel steg steif steigern steigerung steigung steil stein stellenweise ",
    "stellung stellungnahme stellvertreter stempeln sterblich stern stet stets steuerung stich ",
    "stichprobe stichwort stiel stier stift stiftung stil still stilllegen stillschweigen ",
    "stillstand stimmung stimulieren stipendium stirn stock stockwerk stoff stolpern stolz stopp ",
    "stoß strafbar strahlen strahlend strahlung strategie strategisch strecken streicheln ",
    "streichen streifen streiken streiten streitig streitigkeit stressen stressig streu strittig ",
    "stroh strom struktur strukturell strukturieren strömung stube studieren stufe stufenlos ",
    "stuhl stumm stunde stunk stur sturm sturz stute städtisch ständig stück stückweise stündlich ",
    "stürmisch subjektiv substanz suche suchen sucht suggerieren suite summe summieren sumpf ",
    "super suppe sushi svg symbol symbolisch symmetrie symmetrisch sympathie sympathisch symptom ",
    "sync synchron synchronisieren synthese synthetisch system systematik systematisch szenario ",
    "szene säbel säen säge sägen sämtlich säule säure süden sühne sünde süß süße süßen süßigkeit ",
    "tabak tabellarisch tabelle tablette tabu tacho tadellos tafel tag tage tagebuch tagelang ",
    "tagen tagesordnung tags tagsüber takt taktisch taktvoll tal talar talentiert taler talg ",
    "tango tank tankstelle tanne tante tanz tarif tasse tastatur taste tastenkürzel tat tatenlos ",
    "tatkraft tatkräftig tatsache tatsächlich tatze tau taub taube tauen taufe tauglich taxe taxi ",
    "team techniker technisch technologie teddy tee teer teich teig teil teilhaben teilnahme ",
    "teilnehmen teilnehmer teils teilweise telefonieren telefonisch telegramm teleskop ",
    "temperament temperatur tempo temporär tendieren tenne tenor termin terminal termine terrasse ",
    "territorium test testament teuer text theke thema thematik thematisieren theoretisch ",
    "therapie thermometer these thron tick tief tiefe tiefgang tiefgründig tier tierarzt tiger ",
    "timer tinte tipp tisch tischler titan titel toast toben tod todesfall todo tofu toilette ",
    "tolerant toleranz tolerieren toll ton tonic tonne top topas topf topp tor torf torso torte ",
    "tosen total tote tour tourismus tourist trab tradition traditionell traf trage tragfähig ",
    "tragisch tragweite tragödie trainieren training trakt tram trank transaktion transfer ",
    "transferieren transformieren transkribieren transparent transparenz transport transportieren ",
    "traum traut tray treffpunkt treibhaus treibstoff trennung treu treue trick trio trip trist ",
    "tritt triumphieren trocknen trog troll trommeln trompete tropf tross trost trott trotz ",
    "trotzdem trug truhe trunk trupp trust träge träne trüb trübe tube tuch tulpe tumor tun tunke ",
    "turm tuten tutor tweed tweet twist typ type typografie täter tätig tätigkeit täuschen ",
    "täuschung tönen töten tücke tüll tür türke tüte ufer uhr um umbau umbenennen umgebung ",
    "umgekehrt umsetzen umsetzung umstellen umstellung umständlich umwandeln umziehen umzug ",
    "unabhängig unabhängigkeit unangenehm unbedingt unbekannt unbequem und unendlich unerwartet ",
    "ungeduldig ungefähr ungerecht ungewöhnlich unglaublich unglücklich ungültig universität ",
    "unkompliziert unmittelbar unmöglich unnötig unordentlich unregelmäßig uns unser unsicher ",
    "unsicherheit unsichtbar unten unter unterbrechen unterbrechung unterbringen unterdessen ",
    "unterdrücken untergehen untergrund unterhalten unterhaltung unternehmen unternehmer ",
    "unterricht unterrichten unterscheiden unterschied unterschiedlich unterschreiben ",
    "unterschrift unterstreichen unterstützen unterstützung untersuchen untersuchung unterteilen ",
    "untertitel unterwegs unvermeidlich unverständlich unverändert unvollständig unwahrscheinlich ",
    "unwichtig unzufrieden unzuverlässig update url ursprung ursprünglich urteilen vage variabel ",
    "variante variieren vase vater verabreden verabredung verabschieden veranlassen veranstalten ",
    "veranstaltung verantworten verantwortlich verantwortung verarbeiten verarbeitung verbessern ",
    "verbesserung verbieten verbinden verbindlich verbindung verboten verbrauch verbrauchen ",
    "verbrechen verbreiten verbrennen verbringen verdacht verdanken verdienen verdienst ",
    "vereinbaren vereinbarung vereinfachen vereinigen verfahren verfallen verfassen verfassung ",
    "verfehlen verfolgen verfügbar verfügen verfügung vergeben vergeblich vergehen vergessen ",
    "vergleich vergleichbar vergleichen vergnügen vergrößern verhalten verhandeln verhandlung ",
    "verheiratet verhindern verhältnis verifizieren verkaufen verkehren verkehrt verkleinern ",
    "verknüpfen verknüpft verknüpfung verkäufer verkünden verkürzen verlagern verlangen ",
    "verlangsamen verlassen verlauf verlaufen verlegen verleihen verletzen verletzung verlieben ",
    "verliebt verlieren verloren verlängern verlässlich vermehren vermeiden vermerken vermieten ",
    "vermindern vermischen vermissen vermitteln vermittlung vermuten vermutlich vermutung ",
    "vermögen vernachlässigen vernehmen verneinen vernichten vernunft vernünftig verordnung ",
    "verpacken verpackung verpassen verpflichten verpflichtung verraten verrechnen verreisen ",
    "verrichten verringern verrückt versagen versammeln versammlung verschaffen verschenken ",
    "verschicken verschieben verschiebung verschieden verschlechtern verschließen verschlossen ",
    "verschluss verschlüsseln verschlüsselung verschmelzen verschmutzen verschreiben verschulden ",
    "verschweigen verschwenden verschwinden verschärfen versehen versehentlich versenden ",
    "versetzen versichern versicherung versinken version versorgen versorgung versperren ",
    "versprechen verspäten verspätung verstand verstecken verstehen verstellen versterben ",
    "verstopfen verstorben verstoßen verstreichen verständig verständigen verständlich ",
    "verständnis verstärken verstärkung versuchen versuchung versäumen versöhnen vertagen ",
    "vertauschen verteidigen verteidigung verteilen verteilung vertiefen vertikal vertragen ",
    "vertrauen vertraulich vertraut vertreiben vertreten vertreter vertretung vertrieb ",
    "verursachen verurteilen vervielfältigen vervollständigen verwahren verwalten verwalter ",
    "verwaltung verwandeln verwandt verwandte verwarnen verwechseln verwechslung verweigern ",
    "verweilen verweisen verwenden verwendung verwerfen verwerten verwickeln verwirklichen ",
    "verwirren verwirrt verwirrung verwunden verwundern verwöhnen verzeichnen verzeichnis ",
    "verzeihen verzeihung verzerren verzicht verzichten verziehen verzieren verzweifeln ",
    "verzweifelt verzweiflung verzweigen verzögern verzögerung verändern veränderung ",
    "veröffentlichen veröffentlichung video viel viele vielfach vielfalt vielfältig vielleicht ",
    "vielmehr vielseitig vier viertens vierzehn villa virtuell virus visum vital vize vogel vokal ",
    "volk voll vollenden vollkommen vollständig vollziehen volt vom von voneinander vor vorab ",
    "voran vorangehen vorankommen vorantreiben voraussagen voraussehen voraussetzen voraussetzung ",
    "voraussicht voraussichtlich vorbehalt vorbehalten vorbeigehen vorbeikommen vorbereiten ",
    "vorbereitung vorbeugen vorbild vorbringen vordergrund vorderseite voreinstellung ",
    "vorenthalten vorfahrt vorfallen vorfinden vorführen vorgeben vorgehen vorgehensweise ",
    "vorgeschrieben vorgesetzte vorgestern vorgänger vorhaben vorhanden vorherig vorhersage ",
    "vorhersagen vorhersehen vorig vorkehrung vorkommen vorlage vorlagen vorlegen vorlesen ",
    "vorlesung vorletzte vorliebe vorliegen vorläufig vormittag vormittags vornehmen vornehmlich ",
    "vornherein vorrangig vorrecht vorrichten vorrichtung vorrücken vorschau vorschlag ",
    "vorschlagen vorschreiben vorschrift vorsehen vorsetzen vorsicht vorsichtig vorsitzende ",
    "vorsorge vorsorgen vorsprung vorstand vorstehen vorstellen vorstellung vorsätzlich ",
    "vorteilhaft vortragen vortrefflich vorurteil vorweisen vorwerfen vorwiegend vorwärts ",
    "vorzeichen vorzeigen vorzeitig vorziehen vorzugsweise vorzüglich vorübergehen vorübergehend ",
    "votum waage waagerecht wach wache wachs wachstum wacht wade waffe wagen wahl wahlrecht ",
    "wahlweise wahnsinn wahnsinnig wahr wahrhaft wahrheit wahrnehmen wahrnehmung wahrscheinlich ",
    "wahrscheinlichkeit waise wal wald wall walze wand wanderung wange wann wanne war ware warm ",
    "warnung warte warten warteschlange warum warze was waschmaschine wasser wasserdicht watt ",
    "watte web weben weber webseite wechselkurs wechseln wechselwirkung weder weg wegbleiben ",
    "wegen wegfahren wegfallen weggehen wegkommen weglassen weglaufen weglegen wegnehmen ",
    "wegräumen wegwerfen wegziehen weh wehen wehr weich weide weigerung weihe weihnachten weil ",
    "weile wein weise weisheit weit weite weiter weiterbilden weiterbildung weiterfahren ",
    "weiterführen weitergeben weitergehen weiterhelfen weiterhin weiterkommen weiterleiten ",
    "weiterlesen weitermachen weitgehend weitläufig weitreichend weitverbreitet weiß welch welche ",
    "welk welle welt weltbekannt weltkrieg weltmarkt weltraum weltweit wem wen wende wendepunkt ",
    "wenig wenigstens wenn wenngleich wer werden werft werk werkstatt werkstoff werktag werkzeug ",
    "wert wertpapier wertschätzen wertschätzung wertvoll wesen wesentlich wespe west weste ",
    "westlich wettbewerb wette wettkampf wettlauf wettstreit wichtig wichtigkeit wider widerlegen ",
    "widerrufen widersetzen widerspiegeln widersprechen widerspruch widersprüchlich widerstand ",
    "widerstehen wie wieder wiederaufbau wiederaufbauen wiederaufnahme wiedererkennen ",
    "wiederfinden wiedergabe wiedergeben wiederhergestellt wiederherstellen wiederherstellung wiederholen ",
    "wiederholung wiederkehren wiederkommen wiedersehen wiederverwenden wiege wiese wieso wild ",
    "wille willkommen willkürlich wind winde wink wir wird wirklich wirklichkeit wirksamkeit ",
    "wirkungslos wirkungsvoll wirr wirt wirtschaft wirtschaften wirtschaftlich wisch wissenschaft ",
    "wissenschaftler wissenschaftlich wissenswert wissentlich witwe witz wo wobei woche ",
    "wochenende wochentag wofür woge woher wohin wohl wohlbefinden wohlhabend wohlstand ",
    "wohlwollen wohnhaus wohnlich wohnraum wohnsitz wohnzimmer wolf wolke wolle wollen womit ",
    "wonne woran worin wort worte wortlaut wortschatz worum wovon wovor wozu wrack wucht wund ",
    "wunde wunderbar wunderlich wundern wunderschön wundervoll wurde wurf wurm wurst wut wägen ",
    "wählen wären wärme wöchentlich wörter wörterbuch wörtlich wünschen wünschenswert würde ",
    "würdigen würdigung würze wüste wüten yacht yard yoga zacke zahl zahlreich zahlungsmittel ",
    "zahm zahn zahnarzt zange zank zart zauberhaft zaum zaun zebra zeche zecke zeder zeh zehe ",
    "zehn zeichen zeichnen zeichner zeichnung zeigen zeile zeit zeitalter zeitgemäß zeitlich ",
    "zeitlupe zeitpunkt zeitraum zeitschrift zeitweilig zeitweise zelle zelt zentimeter zentrale ",
    "zentrieren zerbrechen zerbrechlich zerfallen zerlegen zerreißen zerschneiden zerstreuen ",
    "zerstören zerstörung zertifikat zertifizieren zeug zeuge ziege ziel zielsetzung zielstrebig ",
    "ziemlich zier zimt zink zinn zins zip zirka zitat zivil zivilisation zoll zone zoo zopf zorn ",
    "zu zubereiten zubereitung zucht zudem zueinander zufallen zufallszahl zuflucht zufrieden ",
    "zufriedenheit zufriedenstellen zufällig zuführen zug zugehörig zugehörigkeit zugleich ",
    "zugreifen zugrunde zugunsten zugänglich zuklappen zukommen zukünftig zulassen zulassung ",
    "zulässig zum zumachen zumindest zunehmen zuneigung zunge zunächst zuordnen zuordnung zur ",
    "zurechnen zurechtfinden zurechtkommen zurechtlegen zurück zurückbehalten zurückbleiben ",
    "zurückblicken zurückbringen zurückdenken zurückdrängen zurückerhalten zurückfahren ",
    "zurückfallen zurückfinden zurückführen zurückgeben zurückgehen zurückgreifen zurückhalten ",
    "zurückhaltung zurückkehren zurückkommen zurücklassen zurücklegen zurückmelden zurücknehmen ",
    "zurückrufen zurückschicken zurücksenden zurücksetzen zurückstellen zurücktreten ",
    "zurückverfolgen zurückweisen zurückzahlen zurückziehen zusammen zusammenarbeit ",
    "zusammenarbeiten zusammenbauen zusammenbrechen zusammenbringen zusammenbruch zusammenfallen ",
    "zusammenfalten zusammenfassen zusammenfassung zusammenfinden zusammenfügen zusammenführen ",
    "zusammengehen zusammengehören zusammenhalt zusammenhalten zusammenhang zusammenhängen ",
    "zusammenklappen zusammenkommen zusammenkunft zusammenleben zusammenlegen zusammennehmen ",
    "zusammenpacken zusammenpassen zusammenrechnen zusammenschließen zusammenschluss ",
    "zusammensetzen zusammensetzung zusammenspiel zusammenstellen zusammenstellung zusammenstoß ",
    "zusammenstoßen zusammensuchen zusammentragen zusammentreffen zusammenwirken zusammenziehen ",
    "zusammenzählen zuschalten zuschauen zuschauer zuschicken zuschlagen zuschließen zuschneiden ",
    "zuschreiben zusenden zusetzen zusichern zusicherung zusperren zuspitzen zusprechen zustande ",
    "zustehen zustellen zustellung zustimmen zustimmung zuständig zuständigkeit zusätzlich zutat ",
    "zuteilen zuteilung zutiefst zutrauen zutreffen zutreffend zuträglich zutun zuverlässig ",
    "zuversicht zuversichtlich zuvor zuvorkommen zuvorkommend zuweisen zuweisung zuwenden ",
    "zuwendung zuziehen zuzüglich zwang zwanglos zwangsweise zwar zweck zwecklos zweckmäßig zwei ",
    "zweideutig zweifach zweifelhaft zweifellos zweifeln zweig zweit zweitausend zweitens zwerg ",
    "zwilling zwingend zwischen zwischendrin zwischendurch zwischenfall zwischenfrage ",
    "zwischenlösung zwischenraum zwischenspiel zwischenstopp zwischensumme zwischenzeit zwölf zäh ",
    "zärtlich zügel zügig älter änderung ärger öde öffentlich öffentlichkeit öffnen öfter ",
    "ökologie ökologisch ökonomie ökonomisch öl ölen ölig übel üben über überblick überblicken ",
    "übereinstimmen überflüssig überhaupt überlegen überlegung übermitteln übermorgen übernachten ",
    "übernehmen überprüfen überprüfung überraschen überraschung überschrift übersetzen übersetzer ",
    "übersetzung übersicht übersichtlich übertragen übertragung übertreiben überwachen ",
    "überwachung überweisen überweisung überwiegend überwinden überzeugen überzeugung übrig ",
    "übrigens übung ",
);

struct BuiltinLexicon {
    language: &'static str,
    words: HashSet<String>,
    ordered: Vec<String>,
}

impl BuiltinLexicon {
    fn from_raw(language: &'static str, raw: &str) -> Self {
        let mut words = HashSet::new();
        let mut ordered = Vec::new();
        for token in raw.split_whitespace() {
            let norm = normalized_word(token);
            if !norm.is_empty() && words.insert(norm.clone()) {
                ordered.push(norm);
            }
        }
        Self {
            language,
            words,
            ordered,
        }
    }
}

static EN_LEXICON: LazyLock<BuiltinLexicon> =
    LazyLock::new(|| BuiltinLexicon::from_raw("en", BUILTIN_EN_WORDS));
static PL_LEXICON: LazyLock<BuiltinLexicon> =
    LazyLock::new(|| BuiltinLexicon::from_raw("pl", BUILTIN_PL_WORDS));
static DE_LEXICON: LazyLock<BuiltinLexicon> =
    LazyLock::new(|| BuiltinLexicon::from_raw("de", BUILTIN_DE_WORDS));

fn lexicon_for(lang: &str) -> &'static BuiltinLexicon {
    match lang {
        "pl" => &PL_LEXICON,
        "de" => &DE_LEXICON,
        _ => &EN_LEXICON,
    }
}

/// Pure-Rust `SpellBackend` backed by the built-in EN/PL/DE lexicons plus lightweight
/// language-aware morphological/inflection matching so regular inflections of known roots
/// are accepted while genuine typos still surface with edit-distance suggestions.
struct BuiltinSpellBackend {
    lexicon: &'static BuiltinLexicon,
}

impl BuiltinSpellBackend {
    fn for_language(lang: &str) -> Self {
        Self {
            lexicon: lexicon_for(lang),
        }
    }

    fn check_lower(&self, lower: &str) -> bool {
        if self.lexicon.words.contains(lower) {
            return true;
        }
        if lower.contains('-') {
            let parts: Vec<&str> = lower.split('-').collect();
            if parts.len() >= 2
                && parts.iter().all(|part| {
                    !part.is_empty()
                        && (part.chars().any(|c| c.is_ascii_digit())
                            || self.check_single_lower(part))
                })
            {
                return true;
            }
        }
        self.check_single_lower(lower)
    }

    fn check_single_lower(&self, lower: &str) -> bool {
        if self.lexicon.words.contains(lower) {
            return true;
        }
        match self.lexicon.language {
            "en" => check_en_inflected(&self.lexicon.words, lower),
            "pl" => check_pl_inflected(&self.lexicon.words, lower),
            "de" => check_de_inflected(&self.lexicon.words, lower),
            _ => false,
        }
    }
}

impl SpellBackend for BuiltinSpellBackend {
    fn language(&self) -> String {
        self.lexicon.language.to_string()
    }

    fn check(&mut self, word: &str) -> bool {
        if matches_word_list(&self.lexicon.words, word) {
            return true;
        }
        let Some(lower) = canonical_case_lower(word) else {
            return false;
        };
        self.check_lower(&lower)
    }

    fn suggest(&mut self, word: &str, max: usize) -> Vec<String> {
        if max == 0 || word.is_empty() {
            return Vec::new();
        }
        let lower = word.to_lowercase();
        let mut found: Vec<(usize, &String)> = self
            .lexicon
            .ordered
            .iter()
            .filter_map(|known| {
                let d = edit_distance(&lower, known, 2);
                (d <= 2).then_some((d, known))
            })
            .collect();
        found.sort_by_key(|(d, _)| *d);
        let capital = word.chars().next().is_some_and(char::is_uppercase);
        found
            .into_iter()
            .take(max)
            .map(|(_, known)| {
                if capital {
                    capitalize_first(known)
                } else {
                    known.clone()
                }
            })
            .collect()
    }
}

/// Returns `Some(word.to_lowercase())` only when `word` follows standard casing:
/// all-lowercase, title-cased (first char uppercase, remaining chars non-uppercase),
/// or all-uppercase (no lowercase chars).
fn canonical_case_lower(word: &str) -> Option<String> {
    let mut chars = word.chars();
    let _first = chars.next()?;
    let rest = chars.as_str();
    let rest_has_upper = rest.chars().any(char::is_uppercase);
    let has_lower = word.chars().any(char::is_lowercase);
    if !rest_has_upper || !has_lower {
        Some(word.to_lowercase())
    } else {
        None
    }
}

fn capitalize_first(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn has_stem_plus(words: &HashSet<String>, stem: &str, suffix: &str, min_chars: usize) -> bool {
    if stem.chars().count() < min_chars {
        return false;
    }
    let mut candidate = String::with_capacity(stem.len() + suffix.len());
    candidate.push_str(stem);
    candidate.push_str(suffix);
    words.contains(&candidate)
}

fn undouble_ascii_consonant(stem: &str) -> Option<&str> {
    let b = stem.as_bytes();
    if b.len() < 3 {
        return None;
    }
    let last = b[b.len() - 1];
    let prev = b[b.len() - 2];
    if last == prev
        && last.is_ascii_lowercase()
        && !matches!(last, b'a' | b'e' | b'i' | b'o' | b'u' | b'w' | b'x' | b'y')
    {
        Some(&stem[..stem.len() - 1])
    } else {
        None
    }
}

fn check_en_inflected(words: &HashSet<String>, w: &str) -> bool {
    if let Some(base) = w.strip_suffix("'s")
        && base.len() >= 2
        && check_en_word(words, base)
    {
        return true;
    }
    if let Some(base) = w.strip_suffix('\'')
        && base.ends_with('s')
        && base.len() >= 3
        && check_en_word(words, base)
    {
        return true;
    }
    check_en_word(words, w)
}

fn check_en_word(words: &HashSet<String>, w: &str) -> bool {
    if words.contains(w) || check_en_suffix(words, w) {
        return true;
    }
    for prefix in [
        "un", "re", "pre", "non", "sub", "auto", "multi", "over", "under", "mis", "dis", "out",
        "inter", "super", "micro", "macro", "cross", "self",
    ] {
        if let Some(rest) = w.strip_prefix(prefix)
            && rest.len() >= 4
            && (words.contains(rest) || check_en_suffix(words, rest))
        {
            return true;
        }
    }
    false
}

fn check_en_suffix(words: &HashSet<String>, w: &str) -> bool {
    // Regular plurals / 3rd-person singular.
    if let Some(stem) = w.strip_suffix('s')
        && stem.len() >= 2
        && !stem.ends_with('s')
        && (words.contains(stem) || check_en_derived(words, stem))
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("es")
        && stem.len() >= 2
        && words.contains(stem)
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("ies")
        && stem.len() >= 2
    {
        let mut y_form = String::with_capacity(stem.len() + 1);
        y_form.push_str(stem);
        y_form.push('y');
        if words.contains(&y_form) || check_en_derived(words, &y_form) {
            return true;
        }
    }
    if let Some(stem) = w.strip_suffix("ves")
        && stem.len() >= 2
        && (has_stem_plus(words, stem, "f", 2) || has_stem_plus(words, stem, "fe", 2))
    {
        return true;
    }

    // Past tense / past participle.
    if let Some(stem) = w.strip_suffix("ied")
        && has_stem_plus(words, stem, "y", 2)
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("ed") {
        if stem.len() >= 3 && words.contains(stem) {
            return true;
        }
        if let Some(short) = undouble_ascii_consonant(stem)
            && short.len() >= 3
            && words.contains(short)
        {
            return true;
        }
    }
    if let Some(stem) = w.strip_suffix('d')
        && stem.len() >= 3
        && stem.ends_with('e')
        && words.contains(stem)
    {
        return true;
    }

    // Present participle / gerund `-ing`.
    if let Some(stem) = w.strip_suffix("ing") {
        if stem.len() >= 2 && words.contains(stem) {
            return true;
        }
        if !stem.ends_with('e') && has_stem_plus(words, stem, "e", 2) {
            return true;
        }
        if let Some(short) = undouble_ascii_consonant(stem)
            && short.len() >= 3
            && words.contains(short)
        {
            return true;
        }
        if let Some(base) = stem.strip_suffix('y')
            && has_stem_plus(words, base, "ie", 1)
        {
            return true;
        }
    }

    // Comparatives / superlatives / agent nouns (`-er`, `-est`, `-ier`, `-iest`).
    for suffix in ["ier", "iest"] {
        if let Some(stem) = w.strip_suffix(suffix)
            && has_stem_plus(words, stem, "y", 2)
        {
            return true;
        }
    }
    for suffix in ["er", "est"] {
        if let Some(stem) = w.strip_suffix(suffix) {
            if stem.len() >= 3 && words.contains(stem) {
                return true;
            }
            if !stem.ends_with('e') && has_stem_plus(words, stem, "e", 3) {
                return true;
            }
            if let Some(short) = undouble_ascii_consonant(stem)
                && short.len() >= 3
                && words.contains(short)
            {
                return true;
            }
        }
    }

    // Adverbs (`-ly`, `-ily`, `-ally`, `-le` -> `-ly`, `-ll` + `-y`).
    if let Some(stem) = w.strip_suffix("ily")
        && has_stem_plus(words, stem, "y", 2)
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("ally")
        && stem.len() >= 3
        && stem.ends_with("ic")
        && words.contains(stem)
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("ly") {
        if stem.len() >= 3 && words.contains(stem) {
            return true;
        }
        if has_stem_plus(words, stem, "le", 2) {
            return true;
        }
    }
    if w.ends_with("lly") {
        let stem = &w[..w.len() - 1];
        if stem.len() >= 3 && words.contains(stem) {
            return true;
        }
    }

    check_en_derived(words, w)
}

fn check_en_derived(words: &HashSet<String>, w: &str) -> bool {
    // Allow plural of `-ing` / `-er` agent nouns (e.g. `settings`, `shortcuts`, `outliners`, `wrappers`).
    if let Some(stem) = w.strip_suffix("ing") {
        if stem.len() >= 3 && words.contains(stem) {
            return true;
        }
        if !stem.ends_with('e') && has_stem_plus(words, stem, "e", 3) {
            return true;
        }
        if let Some(short) = undouble_ascii_consonant(stem)
            && short.len() >= 3
            && words.contains(short)
        {
            return true;
        }
    }
    if let Some(stem) = w.strip_suffix("er") {
        if stem.len() >= 3 && words.contains(stem) {
            return true;
        }
        if !stem.ends_with('e') && has_stem_plus(words, stem, "e", 3) {
            return true;
        }
        if let Some(short) = undouble_ascii_consonant(stem)
            && short.len() >= 3
            && words.contains(short)
        {
            return true;
        }
    }

    // `-ness` / `-iness`
    if let Some(stem) = w.strip_suffix("iness")
        && has_stem_plus(words, stem, "y", 2)
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("ness")
        && stem.len() >= 3
        && words.contains(stem)
    {
        return true;
    }

    // `-ment`
    if let Some(stem) = w.strip_suffix("ment")
        && stem.len() >= 3
        && (words.contains(stem) || has_stem_plus(words, stem, "e", 3))
    {
        return true;
    }

    // `-able` / `-ably` / `-ability` / `-ible` / `-ibly` / `-ibility`
    for suffix in ["able", "ably", "ability"] {
        if let Some(stem) = w.strip_suffix(suffix) {
            if stem.len() >= 3 && (words.contains(stem) || has_stem_plus(words, stem, "e", 3)) {
                return true;
            }
            if let Some(short) = undouble_ascii_consonant(stem)
                && short.len() >= 3
                && words.contains(short)
            {
                return true;
            }
            if let Some(base) = stem.strip_suffix('i')
                && has_stem_plus(words, base, "y", 2)
            {
                return true;
            }
        }
    }
    for suffix in ["ible", "ibly", "ibility"] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.len() >= 4
            && (words.contains(stem) || has_stem_plus(words, stem, "e", 4))
        {
            return true;
        }
    }

    // `-ful` / `-fully` / `-less` / `-lessly` / `-lessness`
    for suffix in ["ful", "fully", "less", "lessly", "lessness"] {
        if let Some(stem) = w.strip_suffix(suffix) {
            if stem.len() >= 3 && words.contains(stem) {
                return true;
            }
            if let Some(base) = stem.strip_suffix('i')
                && has_stem_plus(words, base, "y", 2)
            {
                return true;
            }
        }
    }

    // `-al`
    if let Some(stem) = w.strip_suffix("al")
        && stem.len() >= 3
        && (words.contains(stem) || has_stem_plus(words, stem, "e", 3))
    {
        return true;
    }

    // `-ication` / `-ation` / `-tion`
    if let Some(stem) = w.strip_suffix("ication")
        && has_stem_plus(words, stem, "y", 3)
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("ation")
        && stem.len() >= 3
        && (words.contains(stem) || has_stem_plus(words, stem, "e", 3))
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("tion")
        && stem.len() >= 3
        && (has_stem_plus(words, stem, "t", 3) || has_stem_plus(words, stem, "te", 3))
    {
        return true;
    }

    // `-ive` / `-ively` / `-ivity`
    for suffix in ["ive", "ively", "ivity"] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.len() >= 3
            && (words.contains(stem) || has_stem_plus(words, stem, "e", 3))
        {
            return true;
        }
    }

    // `-ize` / `-ized` / `-izing` / `-izer` / `-ise` / `-ised` / `-ising`
    for suffix in ["ize", "ized", "izing", "izer", "ise", "ised", "ising"] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.len() >= 3
            && words.contains(stem)
        {
            return true;
        }
    }

    // `-ship` / `-hood` / `-ward` / `-wards` / `-wise`
    for suffix in ["ship", "hood", "ward", "wards", "wise"] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.len() >= 3
            && words.contains(stem)
        {
            return true;
        }
    }

    false
}

fn is_pl_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'ą' | 'ę' | 'ó')
}

fn ends_with_pl_consonant(s: &str) -> bool {
    s.chars().next_back().is_some_and(|c| !is_pl_vowel(c))
}

fn check_pl_inflected(words: &HashSet<String>, w: &str) -> bool {
    // Reject doubled trailing vowel typos like `notatkaa`.
    if w.ends_with("aa")
        || w.ends_with("ee")
        || w.ends_with("yy")
        || w.ends_with("uu")
        || w.ends_with("ąą")
        || w.ends_with("ęę")
    {
        return false;
    }

    // Masculine / consonant-final noun inflections (`notatnik` -> `notatnika`, `notatniku`, `notatników`).
    for suffix in [
        "ami", "ach", "owi", "ów", "om", "em", "ie", "ze", "ce", "a", "u", "e", "i", "y",
    ] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.chars().count() >= 3
            && ends_with_pl_consonant(stem)
            && words.contains(stem)
        {
            return true;
        }
    }

    // Feminine `-a` noun inflections + `k`/`g` palatalization (`przeglądarka` -> `przeglądarce`).
    if let Some(stem) = w.strip_suffix("ce")
        && has_stem_plus(words, stem, "ka", 3)
    {
        return true;
    }
    if let Some(stem) = w.strip_suffix("dze")
        && has_stem_plus(words, stem, "ga", 3)
    {
        return true;
    }
    for suffix in ["ami", "ach", "om", "i", "y", "ę", "ą", "e", "o"] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.chars().count() >= 3
            && (ends_with_pl_consonant(stem) || stem.ends_with('i'))
            && has_stem_plus(words, stem, "a", 3)
        {
            return true;
        }
    }

    // Neuter `-e` / `-o` noun inflections (`zadanie` -> `zadaniu`, `zadaniem`, `zadaniami`).
    for suffix in ["ami", "ach", "om", "em", "a", "u", "i", "y"] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.chars().count() >= 3
            && (has_stem_plus(words, stem, "e", 3) || has_stem_plus(words, stem, "o", 3))
        {
            return true;
        }
    }

    // Adjective `-y` / `-i` inflections (`lokalny` -> `lokalnie`, `lokalnego`, `lokalnych`).
    for suffix in [
        "iego", "iemu", "ości", "ość", "ego", "emu", "ymi", "imi", "ych", "ich", "iej", "ym", "im",
        "ej", "ie", "a", "e", "o", "ą", "i", "y",
    ] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.chars().count() >= 3
            && ends_with_pl_consonant(stem)
            && (has_stem_plus(words, stem, "y", 3) || has_stem_plus(words, stem, "i", 3))
        {
            return true;
        }
    }

    // Verb inflections (`-ać`, `-ować`, `-ić`, `-yć`).
    for suffix in [
        "ających", "ający", "ająca", "ające", "ając", "anych", "aniem", "anie", "ania", "aniu",
        "acie", "amy", "asz", "ają", "ała", "ało", "ali", "ały", "any", "ana", "ane", "am", "ał",
        "aj", "a",
    ] {
        if let Some(stem) = w.strip_suffix(suffix)
            && has_stem_plus(words, stem, "ać", 3)
        {
            return true;
        }
    }
    for suffix in [
        "ujących", "ujący", "ująca", "ujące", "ując", "owanych", "owaniem", "owanie", "owania",
        "owaniu", "owany", "owana", "owane", "ujecie", "ujemy", "ujesz", "owała", "owało", "owali",
        "owały", "ował", "ują", "uje", "uję", "uj",
    ] {
        if let Some(stem) = w.strip_suffix(suffix)
            && has_stem_plus(words, stem, "ować", 3)
        {
            return true;
        }
    }
    for suffix in [
        "eniem", "enie", "enia", "eniu", "onych", "ony", "ona", "one", "icie", "ycie", "isz",
        "ysz", "imy", "ymy", "iła", "yła", "iło", "yło", "ili", "yli", "iły", "yły", "ił", "ył",
        "ąc", "ący", "ąca", "ące", "ą", "i", "y",
    ] {
        if let Some(stem) = w.strip_suffix(suffix)
            && (has_stem_plus(words, stem, "ić", 3) || has_stem_plus(words, stem, "yć", 3))
        {
            return true;
        }
    }

    false
}

fn check_de_inflected(words: &HashSet<String>, w: &str) -> bool {
    // Common German adjective / noun / verb inflections and derivations.
    for suffix in [
        "ungen", "heiten", "keiten", "lichen", "licher", "liches", "ische", "ischen", "ischer",
        "isches", "baren", "barer", "bares", "enden", "ender", "endes", "liche", "bare", "ende",
        "igen", "iger", "iges", "isch", "lich", "heit", "keit", "ung", "bar", "end", "ige", "ten",
        "tet", "test", "te", "en", "er", "es", "em", "st", "ig", "e", "n", "s", "t",
    ] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.chars().count() >= 4
            && words.contains(stem)
        {
            return true;
        }
    }

    // German verb conjugation from `-en` / `-n` infinitives (`speichern` -> `speichert`).
    for suffix in [
        "enden", "ender", "endes", "ende", "end", "test", "ten", "tet", "te", "st", "t", "e",
    ] {
        if let Some(stem) = w.strip_suffix(suffix)
            && stem.chars().count() >= 3
            && (has_stem_plus(words, stem, "en", 3) || has_stem_plus(words, stem, "n", 3))
        {
            return true;
        }
    }

    // German past participle `ge-` prefix (`speichern` -> `gespeichert`, `öffnen` -> `geöffnet`).
    if let Some(rest) = w.strip_prefix("ge") {
        for suffix in [
            "eten", "eter", "etes", "ete", "et", "ten", "ter", "tes", "te", "t",
        ] {
            if let Some(stem) = rest.strip_suffix(suffix)
                && stem.chars().count() >= 3
                && (has_stem_plus(words, stem, "en", 3) || has_stem_plus(words, stem, "n", 3))
            {
                return true;
            }
        }
    }

    false
}

/// Pure-Rust spellcheck state kept per `AppShell`.
#[derive(Debug, Clone)]
pub struct SpellState {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub dictionary: Vec<String>,
    pub ignored: Vec<String>,
}

impl Default for SpellState {
    fn default() -> Self {
        Self {
            enabled: true,
            languages: vec!["en".to_string(), "pl".to_string(), "de".to_string()],
            dictionary: Vec::new(),
            ignored: Vec::new(),
        }
    }
}

impl SpellState {
    pub fn load_from_vault(&mut self, vault: &mut Vault, ui_language: UiLanguage) {
        if self.languages.is_empty() {
            let ui_tag = match ui_language {
                UiLanguage::Pl => "pl",
                UiLanguage::En => "en",
                UiLanguage::De => "de",
            };
            self.languages = resolve_languages("", ui_tag, "en", &["en", "pl", "de"]);
        }
        self.dictionary.clear();
        if let Some(raw) = vault.read_text(DICTIONARY_REL_PATH) {
            let mut seen = HashSet::new();
            for line in raw.lines() {
                let w = normalized_word(line.trim());
                if !w.is_empty() && seen.insert(w.clone()) {
                    self.dictionary.push(w);
                }
            }
            self.dictionary.sort();
        }
    }

    pub fn add_word(
        &mut self,
        vault: &mut Vault,
        raw_word: &str,
    ) -> Result<SpellConfigResult, RpcError> {
        let word = normalized_word(raw_word.trim());
        if word.is_empty() {
            return Err(RpcError::invalid_params("Word must not be empty"));
        }
        if !self.dictionary.iter().any(|w| w == &word) {
            self.dictionary.push(word);
            self.dictionary.sort();
        }
        let body = if self.dictionary.is_empty() {
            String::new()
        } else {
            format!("{}\n", self.dictionary.join("\n"))
        };
        if !vault.write_text(DICTIONARY_REL_PATH, &body, ChangeSource::User) {
            return Err(RpcError::internal(format!(
                "Failed to save dictionary: {}",
                vault.error_string()
            )));
        }
        Ok(self.config_snapshot())
    }

    pub fn ignore_word(&mut self, raw_word: &str) -> Result<SpellConfigResult, RpcError> {
        let word = normalized_word(raw_word.trim());
        if word.is_empty() {
            return Err(RpcError::invalid_params("Word must not be empty"));
        }
        if !self.ignored.iter().any(|w| w == &word) {
            self.ignored.push(word);
        }
        Ok(self.config_snapshot())
    }

    pub fn set_config(
        &mut self,
        params: &SpellSetConfigParams,
        vault: Option<&mut Vault>,
    ) -> Result<SpellConfigResult, RpcError> {
        if let Some(enabled) = params.enabled {
            self.enabled = enabled;
        }
        if let Some(langs) = &params.languages {
            let cleaned: Vec<String> = langs
                .iter()
                .map(|l| l.trim().to_ascii_lowercase())
                .filter(|l| matches!(l.as_str(), "en" | "pl" | "de"))
                .collect();
            if !cleaned.is_empty() {
                self.languages = cleaned;
            }
        }
        if let Some(words) = &params.dictionary_words {
            let mut next = Vec::new();
            for raw in words {
                let w = normalized_word(raw.trim());
                if !w.is_empty() && !next.iter().any(|x| x == &w) {
                    next.push(w);
                }
            }
            next.sort();
            self.dictionary = next;
            if let Some(vault) = vault {
                let body = if self.dictionary.is_empty() {
                    String::new()
                } else {
                    format!("{}\n", self.dictionary.join("\n"))
                };
                if !vault.write_text(DICTIONARY_REL_PATH, &body, ChangeSource::User) {
                    return Err(RpcError::internal(format!(
                        "Failed to save dictionary: {}",
                        vault.error_string()
                    )));
                }
            }
        }
        Ok(self.config_snapshot())
    }

    pub fn config_snapshot(&self) -> SpellConfigResult {
        SpellConfigResult {
            enabled: self.enabled,
            languages: self.languages.clone(),
            dictionary_words: self.dictionary.clone(),
        }
    }

    /// Check `params.text` using `brulion_spell::SpellChecker`, vault vocabulary, and personal list.
    pub fn check_text(&self, params: &SpellCheckParams, index: &VaultIndex) -> SpellCheckResult {
        let langs: Vec<String> = match &params.languages {
            Some(list) if !list.is_empty() => list
                .iter()
                .map(|l| l.trim().to_ascii_lowercase())
                .filter(|l| !l.is_empty())
                .collect(),
            _ => self.languages.clone(),
        };

        if !self.enabled || params.text.trim().is_empty() {
            return SpellCheckResult {
                enabled: self.enabled,
                languages: langs,
                marks: Vec::new(),
                dictionary_words: self.dictionary.clone(),
            };
        }

        let mut checker = SpellChecker::new();
        let backends: Vec<Box<dyn SpellBackend>> = langs
            .iter()
            .map(|lang| Box::new(BuiltinSpellBackend::for_language(lang)) as Box<dyn SpellBackend>)
            .collect();
        checker.set_backends(backends);

        // Treat vault page titles and tags as known notebook vocabulary in addition to personal words.
        let mut extra_personal: Vec<String> = self.dictionary.clone();
        for path in index.paths().iter() {
            let Some(note) = index.note(path.as_ref()) else {
                continue;
            };
            for tok in note
                .title
                .split(|c: char| !c.is_alphanumeric() && c != '\'')
            {
                let norm = normalized_word(tok);
                if norm.chars().count() >= 2 {
                    extra_personal.push(norm);
                }
            }
            for tag in &note.tags {
                for seg in tag.split('/') {
                    let norm = normalized_word(seg);
                    if norm.chars().count() >= 2 {
                        extra_personal.push(norm);
                    }
                }
            }
        }
        let personal_refs: Vec<&str> = extra_personal.iter().map(String::as_str).collect();
        checker.set_personal_words(&personal_refs);
        let ignored_refs: Vec<&str> = self.ignored.iter().map(String::as_str).collect();
        checker.set_ignored_words(&ignored_refs);

        let mut marks = Vec::new();
        let mut line_utf16_start = 0usize;
        for (line_start, line_str) in line_spans(&params.text) {
            for span in find_words(line_str, true) {
                let word = &line_str[span.from..span.to];
                if !checker.is_correct(word) {
                    let suggestions = checker.suggestions(word, 5);
                    marks.push(SpellMarkDto {
                        from: line_utf16_start + byte_to_utf16_offset(line_str, span.from),
                        to: line_utf16_start + byte_to_utf16_offset(line_str, span.to),
                        word: word.to_string(),
                        suggestions,
                    });
                }
            }
            line_utf16_start += byte_to_utf16_offset(line_str, line_str.len());
            if line_start + line_str.len() < params.text.len() {
                line_utf16_start += 1;
            }
        }

        SpellCheckResult {
            enabled: self.enabled,
            languages: langs,
            marks,
            dictionary_words: self.dictionary.clone(),
        }
    }
}

fn line_spans(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            out.push((start, &text[start..idx]));
            start = idx + 1;
        }
    }
    if start <= text.len() {
        out.push((start, &text[start..]));
    }
    out
}

/// Returns the built-in `brulion-writing` presets and limits.
pub fn get_writing_presets() -> WritingPresetsResult {
    let list = presets()
        .into_iter()
        .map(|id| WritingPresetDto {
            id: id.to_string(),
            instruction: preset_instruction(id),
        })
        .collect();
    WritingPresetsResult {
        presets: list,
        max_text: MAX_TEXT,
        max_context: MAX_CONTEXT,
    }
}

/// Computes the word-by-word diff between `before` and `after` using `brulion-writing::diff`.
pub fn compute_writing_diff(params: &WritingDiffParams) -> WritingDiffResult {
    let changes = writing_word_diff(&params.before, &params.after)
        .into_iter()
        .map(|ch| WritingDiffChangeDto {
            kind: match ch.kind {
                ChangeKind::Same => "same",
                ChangeKind::Removed => "removed",
                ChangeKind::Added => "added",
            }
            .to_string(),
            text: ch.text,
        })
        .collect();
    WritingDiffResult { changes }
}

/// Built-in smart typographic input rules evaluated through `brulion-app-editor::inputrules`.
fn default_input_rules() -> Vec<InputRule> {
    vec![
        InputRule::new("<->", "↔"),
        InputRule::new("->", "→"),
        InputRule::new("<-", "←"),
        InputRule::new("=>", "⇒"),
        InputRule::new("!=", "≠"),
        InputRule::new("<=", "≤"),
        InputRule::new(">=", "≥"),
        InputRule::new("...", "…"),
        InputRule::new("--", "—"),
    ]
}

/// Evaluates built-in smart input rules at `cursor` (UTF-16 code-unit offset), skipping code
/// spans, math formulas, URLs, and frontmatter via `brulion-app-editor::inputrules`.
///
/// Returned `from`/`to` offsets are in UTF-16 code units of `params.text`.
pub fn evaluate_input_rule(params: &EditorInputRuleParams) -> EditorInputRuleResult {
    let cursor_byte = utf16_to_byte_offset(&params.text, params.cursor);
    if params.source_mode.unwrap_or(false) && source_input_rule_protected(&params.text, cursor_byte)
    {
        return EditorInputRuleResult {
            matched: false,
            from: 0,
            to: 0,
            replace: String::new(),
        };
    }
    let rules = default_input_rules();
    let typed_utf16 = params.typed.unwrap_or(1);
    let cursor_utf16 = byte_to_utf16_offset(&params.text, cursor_byte);
    let typed_bytes = if typed_utf16 == 0 || cursor_utf16 < typed_utf16 {
        0
    } else {
        let start_byte = utf16_to_byte_offset(&params.text, cursor_utf16 - typed_utf16);
        cursor_byte.saturating_sub(start_byte)
    };
    if let Some(hit) = input_rule_hit(&params.text, cursor_byte, typed_bytes, &rules) {
        EditorInputRuleResult {
            matched: true,
            from: byte_to_utf16_offset(&params.text, hit.from),
            to: byte_to_utf16_offset(&params.text, hit.to),
            replace: hit.replace,
        }
    } else {
        EditorInputRuleResult {
            matched: false,
            from: 0,
            to: 0,
            replace: String::new(),
        }
    }
}

/// Lists blocks across the vault (or a single page) for `((` block reference autocomplete.
pub fn list_vault_block_refs(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &EditorBlocksParams,
) -> EditorBlocksResult {
    let query = params.query.as_deref().unwrap_or("").trim().to_lowercase();
    let limit = params.limit.unwrap_or(24).clamp(1, 100);
    let mut items = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        if let Some(filter_page) = params.page_id.as_deref()
            && path_str != filter_page
        {
            continue;
        }
        let page_title = index
            .note(path_str)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| path_str.to_string());
        let Some(content) = vault.read_text(path_str) else {
            continue;
        };
        let doc = BlockDocument::new(&content);
        for i in 0..doc.count() {
            let entry = doc.at(i);
            if entry.kind == BlockKind::Frontmatter {
                continue;
            }
            let text = entry.body.trim();
            if text.is_empty() {
                continue;
            }
            if !query.is_empty()
                && !text.to_lowercase().contains(&query)
                && !page_title.to_lowercase().contains(&query)
                && !entry.block_id.to_lowercase().contains(&query)
            {
                continue;
            }
            items.push(EditorBlockRefDto {
                page_id: path_str.to_string(),
                page_title: page_title.clone(),
                block_id: format!("blk-{}", entry.uid),
                explicit_id: (!entry.block_id.is_empty()).then(|| entry.block_id.clone()),
                text: text.chars().take(160).collect(),
                line: entry.line,
            });
            if items.len() >= limit {
                return EditorBlocksResult { items };
            }
        }
    }

    EditorBlocksResult { items }
}

/// Lists headings and aliases across the vault (or for a specific page) for `[[Page#Heading]]`
/// autocomplete.
pub fn list_vault_headings(
    _vault: &Vault,
    index: &VaultIndex,
    params: &EditorHeadingsParams,
) -> EditorHeadingsResult {
    let page_filter = params
        .page_title
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let query = params.query.as_deref().unwrap_or("").trim().to_lowercase();
    let mut items = Vec::new();

    for path in index.paths().iter() {
        let path_str = path.as_ref();
        let Some(note) = index.note(path_str) else {
            continue;
        };
        if !page_filter.is_empty()
            && note.title.to_lowercase() != page_filter
            && !note.title.to_lowercase().contains(&page_filter)
            && !note
                .aliases
                .iter()
                .any(|a| a.to_lowercase().contains(&page_filter))
        {
            continue;
        }
        let first_alias = note.aliases.first().cloned();

        for heading in &note.headings {
            let text = heading.text.trim();
            if text.is_empty() {
                continue;
            }
            if !query.is_empty() && !text.to_lowercase().contains(&query) {
                continue;
            }
            items.push(EditorHeadingRefDto {
                page_id: path_str.to_string(),
                page_title: note.title.clone(),
                heading: text.to_string(),
                level: u8::try_from(heading.level.clamp(1, 6)).unwrap_or(2),
                alias: first_alias.clone(),
            });
            if items.len() >= 40 {
                return EditorHeadingsResult { items };
            }
        }
    }

    EditorHeadingsResult { items }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use brulion_vault::{MemFs, SystemClock, Vault, VaultFs};

    #[test]
    fn spell_checker_detects_typos_and_learns_notebook_dictionary_words() {
        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/vault"));
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        assert!(vault.write_text("notes.md", "- Hello wrold\n", ChangeSource::User));
        let mut index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));
        index.update("notes.md", "- Hello wrold\n");

        let mut spell = SpellState::default();
        spell.load_from_vault(&mut vault, UiLanguage::En);

        let checked = spell.check_text(
            &SpellCheckParams {
                text: "Hello wrold from Brulion".to_string(),
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        assert!(checked.marks.iter().any(|m| m.word == "wrold"));
        assert!(!checked.marks.iter().any(|m| m.word == "Hello"));
        assert!(!checked.marks.iter().any(|m| m.word == "Brulion"));
        let typo = checked.marks.iter().find(|m| m.word == "wrold").unwrap();
        assert!(typo.suggestions.iter().any(|s| s == "world"));

        // Persist into `.brulion/dictionary.txt` and verify it clears the mark
        spell.add_word(&mut vault, "wrold").expect("add word");
        let after = spell.check_text(
            &SpellCheckParams {
                text: "Hello wrold".to_string(),
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        assert!(after.marks.is_empty());
        assert!(
            vault
                .read_text(DICTIONARY_REL_PATH)
                .unwrap()
                .contains("wrold")
        );
    }

    #[test]
    fn writing_presets_diff_and_input_rules_work() {
        let presets = get_writing_presets();
        assert!(presets.presets.iter().any(|p| p.id == "shorter"));
        assert!(presets.presets.iter().any(|p| p.id == "grammar"));

        let diff = compute_writing_diff(&WritingDiffParams {
            before: "The quick brown fox".to_string(),
            after: "The fast brown fox".to_string(),
        });
        assert!(
            diff.changes
                .iter()
                .any(|c| c.kind == "removed" && c.text.contains("quick"))
        );
        assert!(
            diff.changes
                .iter()
                .any(|c| c.kind == "added" && c.text.contains("fast"))
        );

        let hit = evaluate_input_rule(&EditorInputRuleParams {
            text: "a ->".to_string(),
            cursor: 4,
            typed: Some(1),
            source_mode: Some(false),
        });
        assert!(hit.matched);
        assert_eq!(hit.replace, "→");

        let ignored = evaluate_input_rule(&EditorInputRuleParams {
            text: "`a ->".to_string(),
            cursor: 5,
            typed: Some(1),
            source_mode: Some(false),
        });
        assert!(!ignored.matched);
    }

    #[test]
    fn builtin_word_lists_are_sorted_deduplicated_and_exclude_test_typos() {
        for (lang, raw) in [
            ("en", BUILTIN_EN_WORDS),
            ("pl", BUILTIN_PL_WORDS),
            ("de", BUILTIN_DE_WORDS),
        ] {
            let words: Vec<&str> = raw.split_whitespace().collect();
            assert!(
                words.len() >= 1500,
                "{lang} built-in list should contain broad vocabulary (got {})",
                words.len()
            );
            for pair in words.windows(2) {
                assert!(
                    pair[0] < pair[1],
                    "{lang} built-in list not strictly sorted/deduplicated at {:?} >= {:?}",
                    pair[0],
                    pair[1]
                );
            }
            for typo in [
                "wrold", "teh", "recieve", "speling", "notatkaa", "błedny", "feler",
            ] {
                assert!(
                    !words.contains(&typo),
                    "{lang} built-in list must not contain typo '{typo}'"
                );
            }
        }
    }

    #[test]
    fn english_demo_vault_and_common_prose_have_zero_false_positives() {
        let index = VaultIndex::new(brulion_notebook::dialect_config(
            &brulion_vault::config::VaultConfig::default(),
        ));
        let spell = SpellState::default();

        let demo_passages = [
            "- Morning check-in inside the browser vault — see [[Welcome to Brulion]] #start",
            "  - Everything runs locally in WebAssembly with zero cloud dependency",
            "- Review [[WASM Architecture]] and IndexedDB snapshot persistence #brulion/wasm",
            "- [ ] Explore outliner shortcuts and Nocny 2 theme 📅 2026-12-10 ⏰! 2026-12-10 18:00 ⏫ #brulion/wasm",
            "- [ ] Capture a quick scratch note 📅 2026-12-09 #start",
            "- [x] Launch Brulion in the browser ✅ 2026-12-10 #start",
            "- Yesterday's notes on [[WASM Architecture]] and the shared Rust core #rust/wasm",
            "  - Outliner editing, full-text search, and link graph run 100% offline",
            "- ## Getting started",
            "- Brulion is a fast offline-first Markdown notebook running directly in your browser #start #brulion/wasm",
            "  - Write in outline mode (Tab / Shift+Tab, folding, undo/redo)",
            "  - Connect ideas via [[WASM Architecture]] and organize with nested tags",
            "- ## Browser capabilities",
            "- Live VaultIndex search, tasks with due dates, calendar, link graph, and ZIP backups",
            "- [ ] Create a ZIP backup of the browser notebook 📅 2026-12-11 #brulion/wasm",
            "- ## Shared Rust core",
            "- `brulion-wasm` wraps the exact same pure-Rust `brulion-app-shell` crate used by Tauri v2 #rust/wasm #brulion/wasm",
            "- Also read the starter guide in [[Welcome to Brulion]]",
            "- JSON snapshots let the browser persist the entire notebook into IndexedDB or OPFS",
            "- [ ] Verify snapshot restoration across page reloads 📅 2026-12-11 #rust/wasm",
            "- [x] Wire the typed RPC bridge matching `WasmBridge` ✅ 2026-12-10 #rust/wasm",
            "- ## Priorities for today",
            "- [ ] One top priority",
            "- ## Notes & observations",
            "Keyboard shortcuts, checklist template, organizing nested folders, verifying backups, and pure-Rust architecture work smoothly.",
        ]
        .join("\n");

        let result = spell.check_text(
            &SpellCheckParams {
                text: demo_passages,
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        assert!(
            result.marks.is_empty(),
            "Expected 0 false positives on English demo vault, got: {:?}",
            result.marks.iter().map(|m| &m.word).collect::<Vec<_>>()
        );
    }

    #[test]
    fn polish_demo_vault_and_diacritics_have_zero_false_positives() {
        let index = VaultIndex::new(brulion_notebook::dialect_config(
            &brulion_vault::config::VaultConfig::default(),
        ));
        let spell = SpellState::default();

        let demo_passages = [
            "- Poranny przegląd notatnika w przeglądarce — zobacz [[Witaj w Brulionie]] #start",
            "  - Wszystko działa lokalnie w WebAssembly bez wysyłania danych na serwer",
            "- Omówić moduł [[Architektura WASM]] i eksport migawki do IndexedDB #brulion/wasm",
            "- [ ] Przejrzeć skróty outlinera i motyw Nocny 2 📅 2026-12-10 ⏰! 2026-12-10 18:00 ⏫ #brulion/wasm",
            "- [ ] Dopisać przykładową notatkę roboczą 📅 2026-12-09 #start",
            "- [x] Uruchomić Brulion w przeglądarce ✅ 2026-12-10 #start",
            "- Wczorajsze notatki o [[Architektura WASM]] i wspólnym rdzeniu w Rust #rust/wasm",
            "  - Edytor blokowy, wyszukiwanie pełnotekstowe i graf działają 100% offline",
            "- ## Pierwsze kroki",
            "- Brulion to szybki notatnik Markdown typu offline-first działający także w przeglądarce #start #brulion/wasm",
            "  - Pisz w trybie outlinera (Tab / Shift+Tab, zwijanie gałęzi, undo/redo)",
            "  - Łącz myśli przez [[Architektura WASM]] i porządkuj je zagnieżdżonymi tagami",
            "- ## Możliwości wersji WASM",
            "- Pełny indeks zapytań, zadania z terminami, kalendarz, graf powiązań i kopie ZIP",
            "- [ ] Wyeksportować kopię zapasową notatnika 📅 2026-12-11 #brulion/wasm",
            "- ## Wspólny rdzeń w Rust",
            "- Powłoka `brulion-wasm` owija ten sam czysty rdzeń `brulion-app-shell`, z którego korzysta Tauri v2 #rust/wasm #brulion/wasm",
            "- Zobacz także wprowadzenie w [[Witaj w Brulionie]]",
            "- Migawki JSON pozwalają zapisać cały notatnik w pamięci przeglądarki (IndexedDB lub OPFS)",
            "- [ ] Przetestować przywracanie migawki po przeładowaniu karty 📅 2026-12-11 #rust/wasm",
            "- [x] Podłączyć mostek RPC zgodny z `WasmBridge` ✅ 2026-12-10 #rust/wasm",
            "- ## Priorytety na dziś",
            "- [ ] Jedno najważniejsze zadanie",
            "- ## Notatki i obserwacje",
            "Zażółć gęślą jaźń — wszystkie polskie znaki działają poprawnie.",
        ]
        .join("\n");

        let result = spell.check_text(
            &SpellCheckParams {
                text: demo_passages,
                languages: Some(vec!["pl".to_string(), "en".to_string()]),
            },
            &index,
        );
        assert!(
            result.marks.is_empty(),
            "Expected 0 false positives on Polish demo vault, got: {:?}",
            result.marks.iter().map(|m| &m.word).collect::<Vec<_>>()
        );
    }

    #[test]
    fn german_notebook_prose_has_zero_false_positives() {
        let index = VaultIndex::new(brulion_notebook::dialect_config(
            &brulion_vault::config::VaultConfig::default(),
        ));
        let spell = SpellState::default();

        let demo_passages = [
            "- Willkommen im Brulion Tagebuch im Browser #start",
            "- Alles funktioniert lokal und offline ohne Abhängigkeit von einem Server",
            "- Tastenkürzel, Gliederung, Aufgaben mit Terminen, Kalender und Sicherungskopie",
            "- Schnappschuss wird automatisch gespeichert und nach dem Laden wiederhergestellt",
            "- Verknüpfung zwischen Notizen, Vorlagen, Einstellungen und Wörterbuch prüfen",
        ]
        .join("\n");

        let result = spell.check_text(
            &SpellCheckParams {
                text: demo_passages,
                languages: Some(vec!["de".to_string()]),
            },
            &index,
        );
        assert!(
            result.marks.is_empty(),
            "Expected 0 false positives on German notebook prose, got: {:?}",
            result.marks.iter().map(|m| &m.word).collect::<Vec<_>>()
        );
    }

    #[test]
    fn genuine_misspellings_are_flagged_with_helpful_suggestions() {
        let index = VaultIndex::new(brulion_notebook::dialect_config(
            &brulion_vault::config::VaultConfig::default(),
        ));
        let spell = SpellState::default();

        let en = spell.check_text(
            &SpellCheckParams {
                text: "Hello wrold teh recieve speling".to_string(),
                languages: Some(vec!["en".to_string()]),
            },
            &index,
        );
        for (typo, expected_suggestion) in [
            ("wrold", "world"),
            ("teh", "the"),
            ("recieve", "receive"),
            ("speling", "spelling"),
        ] {
            let mark = en
                .marks
                .iter()
                .find(|m| m.word == typo)
                .unwrap_or_else(|| panic!("Expected EN typo '{typo}' to be flagged"));
            assert!(
                mark.suggestions.iter().any(|s| s == expected_suggestion),
                "Expected suggestion '{expected_suggestion}' for '{typo}', got {:?}",
                mark.suggestions
            );
        }

        let pl = spell.check_text(
            &SpellCheckParams {
                text: "To jest notatkaa i błedny tekst".to_string(),
                languages: Some(vec!["pl".to_string()]),
            },
            &index,
        );
        for (typo, expected_suggestion) in [("notatkaa", "notatka"), ("błedny", "błędny")] {
            let mark = pl
                .marks
                .iter()
                .find(|m| m.word == typo)
                .unwrap_or_else(|| panic!("Expected PL typo '{typo}' to be flagged"));
            assert!(
                mark.suggestions.iter().any(|s| s == expected_suggestion),
                "Expected suggestion '{expected_suggestion}' for '{typo}', got {:?}",
                mark.suggestions
            );
        }

        let de = spell.check_text(
            &SpellCheckParams {
                text: "Ein kleiner feler im Text".to_string(),
                languages: Some(vec!["de".to_string()]),
            },
            &index,
        );
        let mark = de
            .marks
            .iter()
            .find(|m| m.word == "feler")
            .expect("Expected DE typo 'feler' to be flagged");
        assert!(
            mark.suggestions.iter().any(|s| s == "fehler"),
            "Expected suggestion 'fehler' for 'feler', got {:?}",
            mark.suggestions
        );
    }
}

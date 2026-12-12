// The demo's devices and the screens of Lakeside, the sample app they run, as data.
//
// Every picture is a screenshot of Lakeside (Tools/LakesideDemo) on a simulator or an emulator,
// one pixel per point, kept as WebP beside this file in `screens/`. Lakeside's photos come from
// Unsplash and are credited in Tools/LakesideDemo/README.md.
//
// A device has one layout per way it is held (`portrait`, and `landscape` if it turns). A layout
// gives, in points of the upright screen:
//   - `pictures`: the screenshot for each picture name, in light and dark appearance;
//   - `places`: where each control is, which is where a tap reaches it and where the demo draws
//     what changes on it (a busy button, typed text, the heart);
//   - `texts`: where the screen's main texts are, for the accessibility and view tools.
// The flow, which screen shows which picture and where each control leads, is `FLOW` below and
// is the same on every device. Replacing a screenshot needs only a new file of the same name and
// size; moving a control needs only its rectangle here.

/** `[x, y, width, height]` in points of the upright screen. */
export type Box = readonly [number, number, number, number];

export type Appearance = 'light' | 'dark';

/** The screens Lakeside shows, which are also the names posted to the page's parent. */
export type ScreenName =
  | 'signin'
  | 'signing-in'
  | 'stays'
  | 'listing'
  | 'reserving'
  | 'booked'
  | 'trip'
  | 'offline';

export const SCREEN_NAMES: readonly ScreenName[] = [
  'signin', 'signing-in', 'stays', 'listing', 'reserving', 'booked', 'trip', 'offline',
];

/** A screenshot of a whole screen. `signinError` shows the form with its error line. */
export type PictureName =
  | 'listing' | 'booked' | 'trip' | 'offline' | 'stays' | 'signin' | 'signinError';

/** The controls Lakeside's screens have. */
export type PlaceName =
  | 'back' | 'heart' | 'reserve' | 'viewTrip' | 'done' | 'tryAgain' | 'stay' | 'signOut'
  | 'email' | 'password' | 'signIn' | 'errorLine' | 'staysHeart';

/** What a tap on a control does. */
export type Action =
  | { go: ScreenName }
  | { do: 'reserve' | 'favorite' | 'signIn' | 'signOut' | 'focusEmail' | 'focusPassword' };

export interface Control {
  place: PlaceName;
  /** What VoiceOver or TalkBack calls it. */
  label: string;
  /** Lakeside's accessibility identifier. */
  identifier: string;
  role: 'Button' | 'TextField' | 'SecureTextField';
  action: Action;
}

export interface ScreenFlow {
  picture: PictureName;
  /** The picture's controls, in reading order. */
  controls: readonly Control[];
  /** The texts the tools list, by `texts` entry. */
  texts: readonly TextName[];
  /** Whether the screen shows the listing's heart. */
  heart: boolean;
}

export type TextName =
  | 'listingTitle' | 'location' | 'rating' | 'dates' | 'guests' | 'total'
  | 'outcomeTitle' | 'outcomeMessage' | 'tripStatus' | 'tripTitle' | 'tripCode' | 'tripDates'
  | 'tripTotal' | 'staysTitle' | 'signInTitle';

/** What each text says and its identifier, the same on every device. */
export const TEXTS: Record<TextName, { label: string; identifier?: string; heading?: boolean }> = {
  listingTitle: { label: 'Lakeside Cabin', identifier: 'listing_title', heading: true },
  location: { label: 'Dolomites, Italy', identifier: 'location' },
  rating: { label: 'Rated 4.9', identifier: 'rating' },
  dates: { label: 'Dates, Jun 12 – 15', identifier: 'dates' },
  guests: { label: 'Guests, 2 adults', identifier: 'guests' },
  total: { label: 'Total, $384', identifier: 'total' },
  outcomeTitle: { label: 'You’re booked!', identifier: 'outcome_title', heading: true },
  outcomeMessage: { label: 'Lakeside Cabin · Jun 12 – 15', identifier: 'outcome_message' },
  tripStatus: { label: 'Confirmed', identifier: 'trip_status' },
  tripTitle: { label: 'Your trip', identifier: 'trip_title', heading: true },
  tripCode: { label: 'Confirmation, LK-2048', identifier: 'trip_code' },
  tripDates: { label: 'Dates, Jun 12 – 15', identifier: 'trip_dates' },
  tripTotal: { label: 'Paid, $384', identifier: 'trip_total' },
  staysTitle: { label: 'Stays', heading: true },
  signInTitle: { label: 'Welcome back', identifier: 'sign_in_title', heading: true },
};

const back: Control = { place: 'back', label: 'Back', identifier: 'back', role: 'Button', action: { go: 'stays' } };
const heart: Control = {
  place: 'heart', label: 'Save', identifier: 'save_favorite', role: 'Button', action: { do: 'favorite' },
};
const signInForm: readonly Control[] = [
  { place: 'email', label: 'Email', identifier: 'email', role: 'TextField', action: { do: 'focusEmail' } },
  { place: 'password', label: 'Password', identifier: 'password', role: 'SecureTextField', action: { do: 'focusPassword' } },
  { place: 'signIn', label: 'Sign in', identifier: 'sign_in', role: 'Button', action: { do: 'signIn' } },
];
const listingTexts: readonly TextName[] = ['listingTitle', 'location', 'rating', 'dates', 'guests', 'total'];

/** Lakeside's flow: the picture each screen shows and where its controls lead. */
export const FLOW: Record<ScreenName, ScreenFlow> = {
  signin: { picture: 'signin', controls: signInForm, texts: ['signInTitle'], heart: false },
  // While signing in the button is busy and nothing else reacts.
  'signing-in': { picture: 'signin', controls: [], texts: ['signInTitle'], heart: false },
  stays: {
    picture: 'stays',
    controls: [
      { place: 'signOut', label: 'Sign out', identifier: 'sign_out', role: 'Button', action: { do: 'signOut' } },
      { place: 'stay', label: 'Lakeside Cabin, Dolomites, Italy, rated 4.9, $128 night, $384 total', identifier: 'stay_lakeside_cabin', role: 'Button', action: { go: 'listing' } },
    ],
    texts: ['staysTitle'],
    heart: false,
  },
  listing: {
    picture: 'listing',
    controls: [back, heart, { place: 'reserve', label: 'Reserve', identifier: 'reserve', role: 'Button', action: { do: 'reserve' } }],
    texts: listingTexts,
    heart: true,
  },
  reserving: { picture: 'listing', controls: [back, heart], texts: listingTexts, heart: true },
  booked: {
    picture: 'booked',
    controls: [back, heart, { place: 'viewTrip', label: 'View trip', identifier: 'outcome_action', role: 'Button', action: { go: 'trip' } }],
    texts: ['outcomeTitle', 'outcomeMessage'],
    heart: true,
  },
  trip: {
    picture: 'trip',
    controls: [back, heart, { place: 'done', label: 'Done', identifier: 'trip_done', role: 'Button', action: { go: 'listing' } }],
    texts: ['tripStatus', 'tripTitle', 'tripCode', 'tripDates', 'tripTotal'],
    heart: true,
  },
  offline: {
    picture: 'offline',
    controls: [back, heart, { place: 'tryAgain', label: 'Try again', identifier: 'outcome_action', role: 'Button', action: { do: 'reserve' } }],
    texts: [],
    heart: true,
  },
};

/** How a layout's text fields and buttons look, for drawing typed text and busy buttons. */
export interface Styles {
  /** The family for drawn text: the system's on Apple devices, Roboto's look on Android. */
  font: string;
  fieldText: Record<Appearance, string>;
  placeholder: Record<Appearance, string>;
  fieldFill: Record<Appearance, string>;
  /** Text size in fields, and its distance from the field's left edge. */
  fieldFont: number;
  fieldInset: number;
  button: Record<Appearance, string>;
  buttonFont: number;
  error: Record<Appearance, string>;
  errorFont: number;
  /** The background behind the error line. */
  sheet: Record<Appearance, string>;
  /** The colour of a saved heart. */
  heartColor: Record<Appearance, string>;
}

export interface Layout {
  /** The upright screen in points; the pictures have this size in pixels. */
  size: { width: number; height: number };
  pictures: Record<Appearance, Partial<Record<PictureName, URL>>>;
  places: Partial<Record<PlaceName, Box>>;
  /** Where the fields are on the sign-in form with its error line, when they move for it. */
  errorPlaces?: { email: Box; password: Box };
  texts: Partial<Record<TextName, Box>>;
  /** Pictures that show the heart saved; the others show it empty. */
  savedHeartIn: readonly PictureName[];
  /**
   * Where a saved or an empty heart can be copied from, when a picture shows the other one. Without
   * a picture of a saved heart the demo draws one.
   */
  heartFrom: { saved?: PictureName; empty: PictureName };
  /** Stays shows the saved listing's heart on its row (Apple only); in the pictures that show it. */
  staysHeartIn?: readonly Appearance[];
  styles: Styles;
}

export interface DeviceSpec {
  id: string;
  /** The name Tether lists, which is the model's on a fresh simulator or emulator. */
  name: string;
  modelName: string;
  kind: 'simulator' | 'emulator';
  platform: 'ios' | 'android';
  osVersion: string;
  /** Pixels per point of the stream. The pictures are one pixel per point. */
  scale: number;
  portrait: Layout;
  /** The landscape layout, for a device that turns; it has pictures in light appearance only. */
  landscape?: Layout;
  /**
   * A foldable's inner display, in use while it is open; `portrait` is then its cover display. The
   * inner display is portrait natively and held on its side, so its layout is landscape.
   */
  inner?: Layout;
  /** Lakeside's id on this platform. */
  bundleId: string;
  /** Lakeside's process, for the logs. */
  process: string;
  /** The keyboard's key for submitting, as the platform names it in the log. */
  platformName: 'ios' | 'android';
}

const picture = (file: string) => new URL(`./screens/${file}.webp`, import.meta.url);

const appleStyles: Styles = {
  font: '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", system-ui, sans-serif',
  fieldText: { light: '#000000', dark: '#ffffff' },
  placeholder: { light: '#c4c4c7', dark: '#5b5c62' },
  fieldFill: { light: '#f6f7f8', dark: '#22242b' },
  fieldFont: 17,
  fieldInset: 16,
  button: { light: '#105bff', dark: '#105bff' },
  buttonFont: 17,
  error: { light: '#e0382b', dark: '#ff6452' },
  errorFont: 15,
  sheet: { light: '#ffffff', dark: '#16171c' },
  heartColor: { light: '#ff3356', dark: '#ff3c5f' },
};

const androidStyles: Styles = {
  ...appleStyles,
  font: 'Roboto, "Google Sans", system-ui, -apple-system, sans-serif',
  placeholder: { light: '#797d87', dark: '#8a8e98' },
  fieldFont: 16,
  fieldInset: 17,
  buttonFont: 16,
  errorFont: 13,
  sheet: { light: '#ffffff', dark: '#16171c' },
};

/** The iPhone Duo's error line is narrower than the iPhone's, between the password and the button. */
const duoStyles: Styles = { ...appleStyles, errorFont: 13 };

const IPHONE = '00000000-0000-0000-0000-00000000A001';
const DUO = '00000000-0000-0000-0000-00000000A002';
const PIXEL = '00000000-0000-0000-0000-00000000A003';

/** The pictures of one of the iPhone Duo's displays, which has no picture of a wrong password. */
const duoPictures = (display: 'cover' | 'inner'): Layout['pictures'] => {
  const names = ['listing', 'booked', 'trip', 'offline', 'stays', 'signin'] as const;
  const of = (appearance: Appearance) =>
    Object.fromEntries(names.map((name) => [name, picture(`duo-${display}-${appearance}-${name}`)]));
  return { light: of('light'), dark: of('dark') };
};

/** The devices of the demo, in the order the sidebar lists them. */
export const DEVICES: readonly DeviceSpec[] = [
  {
    id: IPHONE,
    name: 'iPhone 17',
    modelName: 'iPhone 17',
    kind: 'simulator',
    platform: 'ios',
    osVersion: '26.3',
    scale: 1,
    bundleId: 'com.example.LakesideDemo',
    process: 'LakesideDemo',
    platformName: 'ios',
    portrait: {
      size: { width: 402, height: 874 },
      pictures: {
        light: {
          listing: picture('iphone-light-listing'),
          booked: picture('iphone-light-booked'),
          trip: picture('iphone-light-trip'),
          offline: picture('iphone-light-offline'),
          stays: picture('iphone-light-stays'),
          signin: picture('iphone-light-signin'),
          signinError: picture('iphone-light-signin-wrong'),
        },
        dark: {
          listing: picture('iphone-dark-listing'),
          booked: picture('iphone-dark-booked'),
          trip: picture('iphone-dark-trip'),
          offline: picture('iphone-dark-offline'),
          stays: picture('iphone-dark-stays'),
          signin: picture('iphone-dark-signin'),
          signinError: picture('iphone-dark-signin-wrong'),
        },
      },
      places: {
        back: [12, 66, 46, 46],
        heart: [350, 71, 35, 35],
        reserve: [21, 742, 360, 51],
        viewTrip: [21, 776, 360, 51],
        done: [21, 776, 360, 51],
        tryAgain: [21, 776, 360, 51],
        stay: [16, 168, 370, 107],
        signOut: [290, 62, 96, 44],
        staysHeart: [326, 213, 18, 17],
        email: [21, 647, 360, 48],
        password: [21, 711, 360, 48],
        signIn: [21, 776, 360, 51],
        errorLine: [20, 740, 362, 24],
      },
      errorPlaces: { email: [21, 615, 360, 48], password: [21, 679, 360, 48] },
      texts: {
        listingTitle: [20, 530, 190, 34],
        location: [20, 572, 122, 20],
        rating: [338, 572, 44, 20],
        dates: [20, 625, 170, 46],
        guests: [218, 625, 164, 46],
        total: [20, 700, 362, 26],
        outcomeTitle: [128, 622, 146, 28],
        outcomeMessage: [104, 656, 194, 20],
        tripStatus: [20, 527, 104, 22],
        tripTitle: [20, 558, 102, 32],
        tripCode: [20, 650, 170, 46],
        tripDates: [218, 650, 164, 46],
        tripTotal: [20, 724, 362, 26],
        staysTitle: [16, 122, 92, 38],
        signInTitle: [20, 592, 182, 34],
      },
      savedHeartIn: ['booked', 'trip'],
      heartFrom: { saved: 'booked', empty: 'listing' },
      staysHeartIn: ['dark'],
      styles: appleStyles,
    },
  },
  {
    id: DUO,
    name: 'iPhone Duo',
    modelName: 'iPhone Duo',
    kind: 'simulator',
    platform: 'ios',
    // The first iOS with an iPhone Duo simulator.
    osVersion: '27.1',
    scale: 1,
    bundleId: 'com.example.LakesideDemo',
    process: 'LakesideDemo',
    platformName: 'ios',
    // The cover display, in use while the Duo is closed.
    portrait: {
      size: { width: 466, height: 678 },
      pictures: duoPictures('cover'),
      places: {
        back: [17, 9, 35, 35],
        heart: [330, 9, 35, 35],
        reserve: [21, 546, 340, 51],
        viewTrip: [21, 580, 340, 51],
        done: [21, 580, 340, 51],
        tryAgain: [21, 580, 340, 51],
        stay: [20, 82, 362, 107],
        signOut: [288, 28, 93, 40],
        email: [21, 451, 340, 48],
        password: [21, 515, 340, 48],
        signIn: [21, 580, 340, 51],
        errorLine: [21, 564, 340, 15],
      },
      texts: {
        listingTitle: [20, 334, 190, 32],
        location: [20, 376, 122, 20],
        rating: [318, 376, 44, 20],
        dates: [20, 430, 165, 44],
        guests: [207, 430, 155, 44],
        total: [20, 504, 341, 26],
        outcomeTitle: [120, 426, 142, 28],
        outcomeMessage: [95, 459, 192, 20],
        tripStatus: [20, 331, 104, 22],
        tripTitle: [20, 361, 100, 32],
        tripCode: [20, 452, 165, 44],
        tripDates: [205, 452, 156, 44],
        tripTotal: [20, 528, 341, 26],
        staysTitle: [20, 30, 74, 36],
        signInTitle: [20, 397, 182, 32],
      },
      savedHeartIn: [],
      heartFrom: { empty: 'listing' },
      styles: duoStyles,
    },
    inner: {
      size: { width: 951, height: 669 },
      pictures: duoPictures('inner'),
      places: {
        back: [17, 9, 35, 35],
        heart: [424, 9, 35, 35],
        reserve: [508, 382, 326, 51],
        viewTrip: [508, 559, 326, 51],
        done: [508, 559, 326, 51],
        tryAgain: [508, 559, 326, 51],
        stay: [2, 134, 845, 107],
        signOut: [752, 25, 94, 47],
        email: [509, 256, 325, 47],
        password: [509, 319, 325, 48],
        signIn: [508, 385, 326, 51],
        errorLine: [509, 368, 325, 15],
      },
      texts: {
        listingTitle: [508, 170, 190, 32],
        location: [508, 212, 120, 20],
        rating: [792, 212, 44, 20],
        dates: [508, 266, 160, 44],
        guests: [690, 266, 146, 44],
        total: [508, 340, 326, 26],
        outcomeTitle: [606, 120, 142, 28],
        outcomeMessage: [578, 152, 196, 20],
        tripStatus: [508, 22, 104, 22],
        tripTitle: [508, 54, 100, 32],
        tripCode: [508, 146, 160, 44],
        tripDates: [690, 146, 146, 44],
        tripTotal: [508, 220, 326, 26],
        staysTitle: [4, 90, 90, 38],
        signInTitle: [508, 202, 182, 32],
      },
      savedHeartIn: [],
      heartFrom: { empty: 'listing' },
      styles: duoStyles,
    },
  },
  {
    id: PIXEL,
    name: 'Pixel 9',
    modelName: 'Pixel 9',
    kind: 'emulator',
    platform: 'android',
    osVersion: '16',
    scale: 1,
    bundleId: 'com.example.lakeside',
    process: 'com.example.lakeside',
    platformName: 'android',
    portrait: {
      size: { width: 393, height: 851 },
      pictures: {
        light: {
          listing: picture('pixel-light-listing'),
          booked: picture('pixel-light-booked'),
          trip: picture('pixel-light-trip'),
          offline: picture('pixel-light-offline'),
          stays: picture('pixel-light-stays'),
          signin: picture('pixel-light-signin'),
        },
        dark: {
          listing: picture('pixel-dark-listing'),
          booked: picture('pixel-dark-booked'),
          trip: picture('pixel-dark-trip'),
          offline: picture('pixel-dark-offline'),
          stays: picture('pixel-dark-stays'),
          signin: picture('pixel-dark-signin'),
        },
      },
      places: {
        back: [10, 54, 48, 48],
        heart: [346, 66, 25, 24],
        reserve: [21, 724, 351, 51],
        viewTrip: [21, 759, 351, 51],
        done: [21, 759, 351, 51],
        tryAgain: [21, 759, 351, 51],
        stay: [20, 125, 353, 89],
        signOut: [292, 64, 82, 42],
        email: [22, 631, 349, 48],
        password: [22, 696, 349, 47],
        signIn: [21, 759, 351, 51],
        errorLine: [22, 744, 349, 15],
      },
      texts: {
        listingTitle: [14, 618, 220, 34],
        outcomeTitle: [118, 609, 158, 28],
        tripTitle: [21, 541, 120, 32],
        staysTitle: [20, 66, 90, 40],
        signInTitle: [20, 577, 182, 34],
      },
      savedHeartIn: [],
      heartFrom: { empty: 'listing' },
      styles: androidStyles,
    },
    landscape: {
      size: { width: 851, height: 393 },
      pictures: {
        light: {
          listing: picture('pixel-landscape-light-listing'),
          booked: picture('pixel-landscape-light-booked'),
          trip: picture('pixel-landscape-light-trip'),
          offline: picture('pixel-landscape-light-offline'),
          stays: picture('pixel-landscape-light-stays'),
          signin: picture('pixel-landscape-light-signin'),
        },
        dark: {},
      },
      places: {
        back: [10, 28, 48, 48],
        heart: [379, 40, 24, 24],
        reserve: [458, 261, 360, 51],
        viewTrip: [458, 297, 360, 50],
        done: [458, 297, 360, 50],
        tryAgain: [458, 297, 360, 51],
        stay: [20, 100, 811, 89],
        signOut: [745, 40, 90, 42],
        email: [459, 135, 358, 48],
        password: [459, 200, 358, 47],
        signIn: [458, 263, 360, 51],
        errorLine: [459, 248, 358, 14],
      },
      texts: {
        listingTitle: [456, 50, 220, 36],
        outcomeTitle: [555, 148, 162, 28],
        tripTitle: [456, 84, 120, 34],
        staysTitle: [20, 38, 90, 40],
        signInTitle: [456, 96, 190, 34],
      },
      savedHeartIn: [],
      heartFrom: { empty: 'listing' },
      styles: androidStyles,
    },
  },
];

export const IPHONE_ID = IPHONE;
export const DUO_ID = DUO;
export const PIXEL_ID = PIXEL;

/** The name of a place's control, for the agent's summaries (`Tap "Reserve"`). */
export function controlLabel(screen: ScreenName, place: PlaceName): string | undefined {
  return FLOW[screen].controls.find((control) => control.place === place)?.label;
}

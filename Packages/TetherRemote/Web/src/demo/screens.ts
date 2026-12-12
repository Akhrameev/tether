// The demo's devices and the screens of Lakeside, the sample app they run, as data.
//
// Every picture is a screenshot of Lakeside (Tools/LakesideDemo) on a simulator or an emulator,
// kept as WebP beside this file in `screens/` at `PICTURE_SCALE` pixels per point and made from a
// capture by `npm run screens` (scripts/screens.ts). Lakeside's photos come from Unsplash and are
// credited in Tools/LakesideDemo/README.md.
//
// A device has one layout per way it is held (`portrait`, and `landscape` if it turns). A layout
// gives, in points of the upright screen:
//   - `pictures`: the screenshot for each picture name, in light and dark appearance;
//   - `places`: where each control is, which is where a tap reaches it and where the demo draws
//     what changes on it (a busy button, typed text, the heart);
//   - `texts`: where the screen's main texts are, for the accessibility and view tools.
// The rectangles are the frames Lakeside's own elements report on the capture (for the round back
// and heart buttons, their touch targets). The flow, which screen shows which picture and where
// each control leads, is `FLOW` below and is the same on every device. Replacing a screenshot
// needs only a new capture of the same name and shape; moving a control needs only its rectangle
// here.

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
  | 'email' | 'password' | 'signIn' | 'errorLine' | 'staysHeart'
  | 'checkIn' | 'houseRules' | 'remindMe' | 'showDistance';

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
  /**
   * What a tap does. A control without one is listed by the tools, as the picture shows it, but a
   * tap on it does nothing (the screen it opens is not in the demo yet).
   */
  action?: Action;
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
  rating: { label: 'Rated 4.9 out of 5', identifier: 'rating' },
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
  place: 'heart', label: 'Save to favorites', identifier: 'save_favorite', role: 'Button', action: { do: 'favorite' },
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
      { place: 'stay', label: 'Lakeside Cabin, Dolomites, Italy · ★ 4.9, $128 night · $384 total', identifier: 'stay_lakeside_cabin', role: 'Button', action: { go: 'listing' } },
      // Check in is on Apple devices only: a layout without its place leaves it out.
      { place: 'checkIn', label: 'Check in', identifier: 'check_in', role: 'Button' },
      { place: 'houseRules', label: 'House rules', identifier: 'house_rules', role: 'Button' },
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
    controls: [
      back,
      heart,
      { place: 'remindMe', label: 'Remind me', identifier: 'trip_reminder', role: 'Button' },
      { place: 'showDistance', label: 'Show distance', identifier: 'trip_distance', role: 'Button' },
      { place: 'done', label: 'Done', identifier: 'trip_done', role: 'Button', action: { go: 'listing' } },
    ],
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
  /** How wide the heart in the heart button is, in points. */
  heartSize: number;
}

export interface Layout {
  /** The upright screen in points; the pictures have this size in pixels. */
  size: { width: number; height: number };
  pictures: Record<Appearance, Partial<Record<PictureName, URL>>>;
  places: Partial<Record<PlaceName, Box>>;
  /** Where the fields are on the sign-in form with its error line, when they move for it. */
  errorPlaces?: { email: Box; password: Box };
  texts: Partial<Record<TextName, Box>>;
  /** Where texts are on the sign-in form with its error line, when they move for it. */
  errorTexts?: Partial<Record<TextName, Box>>;
  /**
   * The heart button's round disc, centred in `places.heart`: its radius in points. A saved or an
   * empty heart is put in the disc alone, so it suits any photo behind the button.
   */
  heartRadius: number;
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
  /** Pixels per point of the stream at its sharpest, which is the pictures' `PICTURE_SCALE`. */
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

/** Pixels per point of the pictures in `screens/`, made by `npm run screens`. */
export const PICTURE_SCALE = 2;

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
  heartColor: { light: '#ff3c5c', dark: '#ff3c5c' },
  heartSize: 16,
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
  heartSize: 16.5,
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
    scale: PICTURE_SCALE,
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
        back: [12, 66, 44, 44],
        heart: [346, 66, 44, 44],
        reserve: [20, 742, 362, 52],
        viewTrip: [20, 776, 362, 52],
        done: [20, 776, 362, 52],
        tryAgain: [20, 776, 362, 52],
        stay: [16, 168, 370, 106],
        signOut: [295, 66, 87, 36],
        staysHeart: [328, 214, 16, 15],
        checkIn: [16, 326, 370, 54],
        houseRules: [16, 380, 370, 54],
        remindMe: [20, 655, 362, 52],
        showDistance: [20, 708, 362, 52],
        email: [20, 646, 362, 50],
        password: [20, 710, 362, 50],
        signIn: [20, 776, 362, 52],
        // The line the capture shows is shorter than some of the demo's: the whole width is free.
        errorLine: [20, 742, 362, 18],
      },
      errorPlaces: { email: [20, 614, 362, 50], password: [20, 678, 362, 50] },
      texts: {
        listingTitle: [20, 528, 186, 38],
        location: [35, 572, 106, 20],
        rating: [341, 572, 41, 20],
        dates: [20, 625, 88, 44],
        guests: [218, 625, 63, 44],
        total: [20, 700, 362, 26],
        outcomeTitle: [130, 622, 142, 28],
        outcomeMessage: [104, 656, 194, 20],
        tripStatus: [21, 417, 102, 20],
        tripTitle: [20, 443, 101, 38],
        tripCode: [20, 538, 79, 44],
        tripDates: [218, 538, 88, 44],
        tripTotal: [20, 613, 362, 26],
        staysTitle: [16, 120, 90, 43],
        signInTitle: [20, 590, 180, 38],
      },
      errorTexts: { signInTitle: [20, 559, 180, 37] },
      heartRadius: 18,
      // Booked and Trip were captured with the listing saved, the other screens with it not.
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
    scale: PICTURE_SCALE,
    bundleId: 'com.example.LakesideDemo',
    process: 'LakesideDemo',
    platformName: 'ios',
    // The cover display, in use while the Duo is closed.
    portrait: {
      size: { width: 466, height: 678 },
      pictures: duoPictures('cover'),
      places: {
        back: [12, 4, 44, 44],
        heart: [326, 4, 44, 44],
        reserve: [20, 546, 342, 52],
        viewTrip: [20, 580, 342, 52],
        done: [20, 580, 342, 52],
        tryAgain: [20, 580, 342, 52],
        stay: [20, 82, 362, 106],
        signOut: [291, 30, 87, 36],
        // Where the iPhone shows a saved listing's heart on its row: left of the chevron.
        staysHeart: [320, 128, 16, 15],
        checkIn: [20, 240, 362, 54],
        houseRules: [20, 294, 362, 54],
        remindMe: [20, 459, 342, 52],
        showDistance: [20, 512, 342, 52],
        email: [20, 450, 342, 50],
        password: [20, 514, 342, 50],
        signIn: [20, 580, 342, 52],
        // There is no capture of a wrong password: the demo writes the line between the
        // password and the button.
        errorLine: [20, 564, 342, 16],
      },
      texts: {
        listingTitle: [20, 332, 186, 38],
        location: [35, 376, 106, 20],
        rating: [321, 376, 41, 20],
        dates: [20, 429, 88, 44],
        guests: [208, 429, 63, 44],
        total: [20, 504, 342, 26],
        outcomeTitle: [120, 426, 142, 28],
        outcomeMessage: [94, 460, 194, 20],
        tripStatus: [21, 221, 102, 20],
        tripTitle: [20, 247, 101, 38],
        tripCode: [20, 342, 79, 44],
        tripDates: [208, 342, 88, 44],
        tripTotal: [20, 417, 342, 26],
        staysTitle: [20, 29, 74, 38],
        signInTitle: [20, 394, 180, 38],
      },
      heartRadius: 18,
      savedHeartIn: [],
      heartFrom: { empty: 'listing' },
      staysHeartIn: [],
      styles: duoStyles,
    },
    inner: {
      size: { width: 951, height: 669 },
      pictures: duoPictures('inner'),
      places: {
        back: [12, 12, 44, 44],
        heart: [420, 12, 44, 44],
        reserve: [508, 381, 327, 52],
        viewTrip: [508, 416, 327, 52],
        done: [508, 471, 327, 52],
        tryAgain: [508, 416, 327, 52],
        stay: [20, 82, 847, 106],
        signOut: [776, 30, 87, 36],
        staysHeart: [805, 128, 16, 15],
        checkIn: [20, 240, 847, 54],
        houseRules: [20, 294, 847, 54],
        remindMe: [508, 350, 327, 52],
        showDistance: [508, 403, 327, 52],
        email: [508, 254, 327, 50],
        password: [508, 318, 327, 50],
        signIn: [508, 384, 327, 52],
        errorLine: [508, 368, 327, 16],
      },
      texts: {
        listingTitle: [508, 168, 186, 37],
        location: [523, 211, 106, 20],
        rating: [794, 211, 41, 20],
        dates: [508, 264, 88, 44],
        guests: [688, 264, 64, 44],
        total: [508, 339, 327, 26],
        outcomeTitle: [600, 262, 142, 28],
        outcomeMessage: [575, 296, 193, 20],
        tripStatus: [509, 112, 102, 20],
        tripTitle: [508, 138, 101, 38],
        tripCode: [508, 233, 78, 44],
        tripDates: [688, 233, 88, 44],
        tripTotal: [508, 308, 327, 26],
        staysTitle: [20, 29, 74, 38],
        signInTitle: [508, 199, 180, 37],
      },
      heartRadius: 18,
      savedHeartIn: [],
      heartFrom: { empty: 'listing' },
      staysHeartIn: [],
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
    scale: PICTURE_SCALE,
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
        heart: [334, 54, 48, 48],
        reserve: [20, 723, 353, 52],
        viewTrip: [20, 759, 353, 52],
        done: [20, 759, 353, 52],
        tryAgain: [20, 759, 353, 52],
        stay: [20, 126, 353, 88],
        signOut: [290, 62, 83, 48],
        houseRules: [20, 267, 353, 56],
        remindMe: [20, 651, 353, 48],
        showDistance: [20, 699, 353, 48],
        email: [20, 630, 353, 50],
        password: [20, 694, 353, 51],
        signIn: [20, 759, 353, 52],
        errorLine: [20, 745, 353, 14],
      },
      texts: {
        listingTitle: [20, 511, 353, 37],
        location: [39, 554, 298, 19],
        rating: [337, 554, 36, 19],
        dates: [20, 606, 176, 43],
        guests: [197, 606, 176, 43],
        total: [20, 680, 353, 27],
        outcomeTitle: [20, 605, 353, 30],
        outcomeMessage: [20, 641, 353, 19],
        tripStatus: [20, 422, 85, 18],
        tripTitle: [20, 446, 353, 38],
        tripCode: [20, 540, 176, 43],
        tripDates: [197, 540, 176, 43],
        tripTotal: [20, 614, 353, 27],
        staysTitle: [20, 64, 270, 42],
        signInTitle: [20, 574, 353, 38],
      },
      heartRadius: 12,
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
        heart: [367, 28, 48, 48],
        reserve: [458, 260, 361, 52],
        viewTrip: [458, 296, 361, 52],
        // Done is below the fold in this capture: only its top 7 points show.
        done: [458, 386, 361, 7],
        tryAgain: [458, 296, 361, 52],
        stay: [20, 100, 811, 88],
        signOut: [748, 36, 83, 48],
        houseRules: [20, 242, 811, 56],
        remindMe: [458, 278, 361, 48],
        showDistance: [458, 326, 361, 48],
        email: [458, 134, 361, 50],
        password: [458, 198, 361, 50],
        signIn: [458, 262, 361, 52],
        errorLine: [458, 248, 361, 14],
      },
      texts: {
        listingTitle: [458, 48, 361, 38],
        location: [476, 92, 307, 18],
        rating: [783, 92, 36, 18],
        dates: [458, 144, 180, 42],
        guests: [638, 144, 181, 42],
        total: [458, 218, 361, 26],
        outcomeTitle: [458, 142, 361, 30],
        outcomeMessage: [458, 178, 361, 19],
        tripStatus: [458, 48, 85, 19],
        tripTitle: [458, 73, 361, 38],
        tripCode: [458, 166, 180, 43],
        tripDates: [638, 166, 181, 43],
        tripTotal: [458, 240, 361, 27],
        staysTitle: [20, 38, 728, 43],
        signInTitle: [458, 78, 361, 38],
      },
      heartRadius: 12,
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

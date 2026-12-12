import { Stack } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { SafeAreaProvider } from 'react-native-safe-area-context';

export default function RootLayout() {
  return (
    <SafeAreaProvider>
      <StatusBar style="light" hidden />
      <Stack
        screenOptions={{
          headerShown: false,
          contentStyle: { backgroundColor: '#0B1020' },
        }}
      >
        {/* Gameplay owns the whole screen: the native VC must report the status bar hidden and the
            home indicator auto-hiding, otherwise iOS 15+ ignores `StatusBar` inside a native stack. */}
        <Stack.Screen
          name="play"
          options={{ statusBarHidden: true, autoHideHomeIndicator: true }}
        />
      </Stack>
    </SafeAreaProvider>
  );
}
